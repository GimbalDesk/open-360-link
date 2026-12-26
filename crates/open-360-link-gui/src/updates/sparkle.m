// Separate executable in Contents/Helpers. The GUI has already confirmed the
// exact release, or the owner explicitly enabled installation on ordinary quit.
#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>
#import "progress.h"
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

@interface UpdateDriver : NSObject <SPUUserDriver, SPUUpdaterDelegate>
@property(nonatomic, copy) NSString *version;
@property(nonatomic, copy) NSString *bundlePath;
@property(nonatomic, copy) NSString *expectedURL;
@property(nonatomic) BOOL restart;
@property(nonatomic) uint64_t expected;
@property(nonatomic) uint64_t received;
@property(nonatomic, copy) NSString *failure;
@property(nonatomic, copy) NSString *primaryFeed;
@property(nonatomic, copy) NSString *mirrorFeed;
@property(nonatomic) BOOL usingMirror;
@property(nonatomic) BOOL checking;
@property(nonatomic) BOOL rateLimited;
@end

@implementation UpdateDriver
- (void)finish:(BOOL)success {
    const char *result = success ? "installed" : (self.failure ?: @"install").UTF8String;
    pwrite(STDIN_FILENO, result, strlen(result), 0);
    open360_progress_end();
    // Drop the inherited installation lock before opening the updated app.
    flock(STDIN_FILENO, LOCK_UN);
    if (self.restart) {
        NSTask *task = [[NSTask alloc] init];
        task.executableURL = [NSURL fileURLWithPath:@"/usr/bin/open"];
        task.arguments = @[@"-n", self.bundlePath];
        task.standardInput = [NSFileHandle fileHandleWithNullDevice];
        if (![task launchAndReturnError:NULL]) exit(1);
        [task waitUntilExit];
        if (task.terminationStatus != 0) exit(1);
    }
    exit(success ? 0 : 1);
}

- (NSString *)feedURLStringForUpdater:(SPUUpdater *)updater {
    return self.usingMirror ? self.mirrorFeed : self.primaryFeed;
}

- (BOOL)accept:(SUAppcastItem *)item {
    return item.signingValidationStatus == SPUAppcastSigningValidationStatusSucceeded &&
           [item.versionString isEqualToString:self.version] &&
           [item.fileURL.absoluteString isEqualToString:self.expectedURL] &&
           !item.isDeltaUpdate && !item.isInformationOnlyUpdate &&
           [item.installationType isEqualToString:@"application"];
}

- (BOOL)updater:(SPUUpdater *)updater shouldProceedWithUpdate:(SUAppcastItem *)item
    updateCheck:(SPUUpdateCheck)check error:(NSError **)error {
    self.checking = NO;
    if ([self accept:item]) return YES;
    self.failure = @"release";
    NSLog(@"Unexpected update %@ or invalid feed signature", item.versionString);
    if (error) *error = [NSError errorWithDomain:@"Open360Link" code:1 userInfo:nil];
    return NO;
}

- (void)showUpdateFoundWithAppcastItem:(SUAppcastItem *)item state:(SPUUserUpdateState *)state
                                reply:(void (^)(SPUUserUpdateChoice))reply {
    self.checking = NO;
    if (![self accept:item]) [self finish:NO];
    reply(SPUUserUpdateChoiceInstall);
}

- (BOOL)updaterShouldRelaunchApplication:(SPUUpdater *)updater { return NO; }
- (BOOL)updater:(SPUUpdater *)updater shouldDownloadReleaseNotesForUpdate:(SUAppcastItem *)item { return NO; }
- (void)showUpdatePermissionRequest:(SPUUpdatePermissionRequest *)request reply:(void (^)(SUUpdatePermissionResponse *))reply {
    reply([[SUUpdatePermissionResponse alloc] initWithAutomaticUpdateChecks:NO sendSystemProfile:NO]);
}
- (void)showReadyToInstallAndRelaunch:(void (^)(SPUUserUpdateChoice))reply {
    open360_progress_set("Installing Open 360 Link…", -1);
    reply(SPUUserUpdateChoiceInstall);
}
- (void)showUpdateInstalledAndRelaunched:(BOOL)relaunched acknowledgement:(void (^)(void))ack {
    ack();
    [self finish:YES];
}
- (void)recordFailure:(NSError *)error {
    if (self.failure) return;
    for (NSError *cause = error; cause; cause = cause.userInfo[NSUnderlyingErrorKey]) {
        if ([cause.domain isEqualToString:NSURLErrorDomain]) self.failure = @"network";
        if (![cause.domain isEqualToString:SUSparkleErrorDomain]) continue;
        // Sparkle 2.11 includes the HTTP status only in the nested description.
        // Use it for diagnostics only, never for deciding what to install.
        if ([cause.localizedDescription containsString:@"(429)"]) self.rateLimited = YES;
        switch (cause.code) {
            case SUAppcastParseError: case SUSignatureError: case SUValidationError:
            case SUNotValidUpdateError: self.failure = @"signature"; return;
            case SUDownloadError: case SUAppcastError: self.failure = @"network"; break;
            case SUAuthenticationFailure: case SUInstallationWriteNoPermissionError:
            case SURunningFromDiskImageError: self.failure = @"access"; return;
            case SUNoUpdateError: self.failure = @"release"; return;
        }
    }
}
- (void)showUpdaterError:(NSError *)error acknowledgement:(void (^)(void))ack {
    [self recordFailure:error];
    NSLog(@"Update failed: %@", error);
    ack();
}
- (void)showUpdateNotFoundWithError:(NSError *)error acknowledgement:(void (^)(void))ack {
    [self showUpdaterError:error acknowledgement:ack];
}
- (void)updater:(SPUUpdater *)updater didAbortWithError:(NSError *)error {
    [self recordFailure:error];
    NSLog(@"Aborted: %@", error);
}

- (void)updater:(SPUUpdater *)updater didFinishUpdateCycleForUpdateCheck:(SPUUpdateCheck)check
          error:(NSError *)error {
    if (!error && !self.failure) return;
    [self recordFailure:error];
    BOOL network = [self.failure isEqualToString:@"network"];
    // Let Sparkle finish the first cycle before attempting the other host.
    // Never switch sources on a signature error, wrong version or DMG failure.
    if (self.checking && network && !self.usingMirror && self.mirrorFeed) {
        self.usingMirror = YES;
        self.failure = nil;
        open360_progress_set("Trying the backup update feed…", -1);
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            [updater checkForUpdates];
        });
        return;
    }
    if (network && self.checking) self.failure = @"feed";
    if (network && self.rateLimited) self.failure = @"limited";
    [self finish:NO];
}

- (void)showUserInitiatedUpdateCheckWithCancellation:(void (^)(void))cancel {
    BOOL mirror = self.usingMirror;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (self.checking && self.usingMirror == mirror && !self.failure) {
            self.failure = @"network";
            cancel();
        }
    });
}
- (void)showDownloadInitiatedWithCancellation:(void (^)(void))cancel {
    self.checking = NO;
    self.rateLimited = NO;
    self.expected = self.received = 0;
    open360_progress_set("Downloading the update…", -1);
}
- (void)showDownloadDidReceiveExpectedContentLength:(uint64_t)length { self.expected = length; }
- (void)showDownloadDidReceiveDataOfLength:(uint64_t)length {
    self.received += length;
    if (self.expected) open360_progress_set("Downloading the update…", (double)self.received / self.expected);
}
- (void)showDownloadDidStartExtractingUpdate { open360_progress_set("Verifying and unpacking the update…", -1); }
- (void)showExtractionReceivedProgress:(double)progress { open360_progress_set("Unpacking the update…", progress); }
- (void)showInstallingUpdateWithApplicationTerminated:(BOOL)terminated retryTerminatingApplication:(void (^)(void))retry {}
- (void)showUpdateReleaseNotesWithDownloadData:(SPUDownloadData *)data {}
- (void)showUpdateReleaseNotesFailedToDownloadWithError:(NSError *)error {}
- (void)dismissUpdateInstallation {}
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        struct stat guard;
        if (argc != 4 || (strcmp(argv[3], "restart") && strcmp(argv[3], "quit")) ||
            fstat(STDIN_FILENO, &guard) != 0 || !S_ISREG(guard.st_mode) ||
            guard.st_size != 0 || guard.st_nlink != 1 || guard.st_uid != geteuid() ||
            flock(STDIN_FILENO, LOCK_EX | LOCK_NB) != 0) return 2;
        pid_t parent = atoi(argv[1]);
        for (int i = 0; i < 600 && getppid() == parent; i++) usleep(100000);
        if (getppid() == parent) return 2;
#ifndef OPEN360_LOCAL_TEST
        if (parent < 2 || getppid() != 1) return 2;
#endif
        UpdateDriver *driver = [[UpdateDriver alloc] init];
        driver.version = @(argv[2]);
        if (![driver.version rangeOfString:@"^[0-9]+[.][0-9]+[.][0-9]+$"
                                     options:NSRegularExpressionSearch].length) return 2;
        driver.restart = strcmp(argv[3], "restart") == 0;
        NSString *path = [NSProcessInfo.processInfo.arguments.firstObject stringByResolvingSymlinksInPath];
        for (int i = 0; i < 3; i++) path = path.stringByDeletingLastPathComponent;
        driver.bundlePath = path;
        NSBundle *host = [NSBundle bundleWithPath:path];
        NSDictionary *info = host.infoDictionary;
        if (!info[@"CFBundleVersion"] ||
            [SUStandardVersionComparator.defaultComparator compareVersion:driver.version
                toVersion:info[@"CFBundleVersion"]] != NSOrderedDescending ||
            !info[@"SUPublicEDKey"] || ![info[@"SURequireSignedFeed"] boolValue] ||
            ![info[@"SUVerifyUpdateBeforeExtraction"] boolValue]) return 2;
        NSString *stem = [NSString stringWithFormat:@"open-360-link-v%@-macos-%@.dmg",
            driver.version, info[@"Open360UpdateArch"]];
        driver.expectedURL = [NSString stringWithFormat:
            @"https://github.com/GimbalDesk/open-360-link/releases/download/v%@/%@", driver.version, stem];
        driver.checking = YES;
        NSString *arch = info[@"Open360UpdateArch"];
        if (![arch isEqual:@"arm64"] && ![arch isEqual:@"x86_64"]) return 2;
        NSString *relative = [NSString stringWithFormat:@"updates/v%@/%@.xml", driver.version, arch];
#ifdef OPEN360_LOCAL_TEST
        if (![info[@"SUFeedURL"] hasPrefix:@"http://127.0.0.1:"]) return 2;
        driver.mirrorFeed = info[@"SUFeedURL"];
        driver.primaryFeed = [NSURL URLWithString:relative relativeToURL:
            [NSURL URLWithString:driver.mirrorFeed]].absoluteString;
        driver.expectedURL = [NSURL URLWithString:stem relativeToURL:
            [NSURL URLWithString:info[@"SUFeedURL"]]].absoluteString;
#else
        if (![info[@"SUFeedURL"] hasPrefix:@"https://"]) return 2;
        driver.primaryFeed = info[@"SUFeedURL"];
        // Keep SUFeedURL compatible with older releases and custom builds.
        NSString *raw = [NSString stringWithFormat:
            @"https://raw.githubusercontent.com/GimbalDesk/open-360-link/update-feeds/%@.xml", arch];
        if ([driver.primaryFeed isEqualToString:raw]) {
            driver.mirrorFeed = raw;
            driver.primaryFeed = [@"https://gimbaldesk.github.io/open-360-link/" stringByAppendingString:relative];
        }
#endif
        [NSApplication sharedApplication];
        if (driver.restart) {
            open360_progress_begin(argv[2]);
            open360_progress_set("Checking the signed release…", -1);
        } else {
            [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        }
        SPUUpdater *updater = [[SPUUpdater alloc] initWithHostBundle:host applicationBundle:host
            userDriver:driver delegate:driver];
        NSError *error = nil;
        if (![updater startUpdater:&error]) {
            NSLog(@"Cannot start Sparkle: %@", error);
            [driver finish:NO];
        }
        [updater checkForUpdates];
        [NSApp run];
        return 1;
    }
}
