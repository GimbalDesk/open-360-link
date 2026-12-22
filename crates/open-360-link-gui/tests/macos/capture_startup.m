#import <AVFoundation/AVFoundation.h>
#include <assert.h>

// Drive the real capture monitor through multi-second periods with no buffers.
static NSTimeInterval uptime;
static void (^onTick)(void);
@interface TestClock : NSObject
@property(class, readonly) TestClock *processInfo;
@property(nonatomic, readonly) NSTimeInterval systemUptime;
@end
@implementation TestClock
+ (TestClock *)processInfo { return [TestClock new]; }
- (NSTimeInterval)systemUptime { return uptime; }
+ (void)sleepForTimeInterval:(NSTimeInterval)duration {
    uptime += duration;
    if (onTick) onTick();
}
@end

#define NSProcessInfo TestClock
#define NSThread TestClock
#import "../../src/video_engine/avfoundation.m"
#undef NSThread
#undef NSProcessInfo

@interface TestFormat : NSObject
@property(nonatomic, readonly) CMVideoFormatDescriptionRef formatDescription;
@end

@implementation TestFormat
// A single 30 fps mode for the lock retry's real format chooser.
- (NSArray *)videoSupportedFrameRateRanges { return @[self]; }
- (double)minFrameRate { return 30; }
- (double)maxFrameRate { return 30; }
- (CMTime)minFrameDuration { return CMTimeMake(1, 30); }
- (instancetype)initWithWidth:(int)width height:(int)height {
    if ((self = [super init])) {
        OSStatus result = CMVideoFormatDescriptionCreate(NULL, kCVPixelFormatType_32BGRA, width,
                                                        height, NULL, &_formatDescription);
        assert(result == noErr);
    }
    return self;
}
- (void)dealloc {
    CFRelease(_formatDescription);
}
@end

// The device, session and output exchange a handful of Objective-C messages.
// Sharing one double lets startRunning observe all three at the moment the stream opens.
@interface TestCapture : NSObject
@property(nonatomic, copy) NSArray<TestFormat *> *formats;
@property(nonatomic, strong) TestFormat *activeFormat;
@property(nonatomic) CMTime activeVideoMinFrameDuration;
@property(nonatomic) CMTime activeVideoMaxFrameDuration;
@property(nonatomic, strong) LinkFrameDelegate *delegate;
@property(nonatomic, strong) dispatch_queue_t callbackQueue;
@property(nonatomic, copy) void (^whenStarting)(void);
@property(nonatomic) BOOL keepOverride;
@property(nonatomic) BOOL lockedByOtherClient;
@property(nonatomic, getter=isSuspended) BOOL suspended;
@property(nonatomic, getter=isConnected) BOOL connected;
@property(nonatomic, readonly) BOOL locked;
@property(nonatomic, readonly, getter=isRunning) BOOL running;
@property(nonatomic, readonly) NSUInteger formatWrites;
@property(nonatomic, readonly) NSUInteger lockAttempts;
@end

@implementation TestCapture
- (BOOL)lockForConfiguration:(NSError **)error {
    assert(!_locked);
    _lockAttempts++;
    if (_lockedByOtherClient) {
        *error = [NSError errorWithDomain:AVFoundationErrorDomain
                                    code:AVErrorDeviceLockedForConfigurationByAnotherProcess
                                userInfo:nil];
        return NO;
    }
    _locked = YES;
    return YES;
}
- (void)unlockForConfiguration {
    assert(_locked);
    _locked = NO;
}
- (void)setActiveFormat:(TestFormat *)format {
    assert(_locked);
    if (!_keepOverride) _activeFormat = format;
    _formatWrites++;
}
- (void)setActiveVideoMinFrameDuration:(CMTime)interval {
    if (!_keepOverride) _activeVideoMinFrameDuration = interval;
}
- (void)setActiveVideoMaxFrameDuration:(CMTime)interval {
    if (!_keepOverride) _activeVideoMaxFrameDuration = interval;
}
- (void)overrideFormat:(TestFormat *)format {
    _activeFormat = format;
    _activeVideoMinFrameDuration = _activeVideoMaxFrameDuration = CMTimeMake(1, 25);
}
- (void)setSampleBufferDelegate:(LinkFrameDelegate *)delegate queue:(dispatch_queue_t)queue {
    _delegate = delegate;
    _callbackQueue = queue;
}
- (void)startRunning {
    assert((_locked || _lockedByOtherClient) && _delegate && !_running);
    _running = YES;
    _whenStarting();
}
- (void)stopRunning {
    assert(!_locked && !_delegate);
    _running = NO;
}
@end

static void deliverSample(TestCapture *capture, TestFormat *format) {
    CMVideoDimensions size = CMVideoFormatDescriptionGetDimensions(format.formatDescription);
    CVPixelBufferRef pixels;
    assert(CVPixelBufferCreate(NULL, size.width, size.height, kCVPixelFormatType_32BGRA,
                               NULL, &pixels) == kCVReturnSuccess);
    CMSampleBufferRef sample;
    CMSampleTimingInfo timing = { CMTimeMake(1, 30), kCMTimeZero, kCMTimeInvalid };
    assert(CMSampleBufferCreateReadyWithImageBuffer(NULL, pixels, format.formatDescription,
                                                    &timing, &sample) == noErr);
    dispatch_sync(capture.callbackQueue, ^{
        [capture.delegate captureOutput:(id)capture didOutputSampleBuffer:sample fromConnection:(id)capture];
    });
    CFRelease(sample);
    CVPixelBufferRelease(pixels);
}

typedef struct {
    size_t width, height;
    uint32_t fps;
    int count;
} Delivered;

static void record(void *context, const uint8_t *pixels, size_t width, size_t height,
                   size_t stride, uint32_t fps) {
    assert(pixels && stride >= width * 4); // Packed BGRA, with optional row padding.
    Delivered *delivered = context;
    *delivered = (Delivered){ width, height, fps, delivered->count + 1 };
}

static bool keepRunning(void *context) {
    (void)context;
    return false;
}

static bool wantLock, reportedLock, stopRequested, recording;
static bool requested(void *context, bool changingFormat) {
    (void)context;
    return wantLock && !(changingFormat && recording);
}
static void report(void *context, bool held) { (void)context; reportedLock = held; }
static bool stopping(void *context) { (void)context; return stopRequested; }

typedef enum {
    SelectedFormat,
    TransientPortrait,
    OnlyLowerRate,
    OnlyOppositeOrientation,
    AlreadyLocked,
} Negotiation;

static void checkStartup(int width, int height, CMTime duration, Negotiation negotiation) {
    TestFormat *wanted = [[TestFormat alloc] initWithWidth:width height:height];
    TestFormat *other = [[TestFormat alloc] initWithWidth:height height:width];
    TestCapture *camera = [TestCapture new];
    camera.connected = YES;
    if (negotiation == AlreadyLocked) {
        camera.lockedByOtherClient = YES;
        [camera overrideFormat:other];
    }
    uint32_t nominalFPS = (uint32_t)llround(1.0 / CMTimeGetSeconds(duration));
    Delivered delivered = {0};
    LinkFrameDelegate *delegate = [LinkFrameDelegate new];
    delegate->context = &delivered;
    delegate->frame = record;
    atomic_init(&delegate->frames, 0);
    atomic_init(&delegate->fps, 0);
    __weak TestCapture *weakCamera = camera;
    camera.whenStarting = ^{
        TestCapture *capture = weakCamera;
        if (negotiation == AlreadyLocked) {
            assert(capture.activeFormat == other && !capture.locked);
            return;
        }
        assert(capture.activeFormat == wanted);
        assert(CMTimeCompare(capture.activeVideoMinFrameDuration, duration) == 0);
        assert(CMTimeCompare(capture.activeVideoMaxFrameDuration, duration) == 0);
        if (negotiation != SelectedFormat) {
            [capture overrideFormat:negotiation == OnlyLowerRate ? wanted : other];
            if (negotiation == OnlyLowerRate)
                capture.activeVideoMaxFrameDuration = CMTimeMake(1, 15); // Negotiated range: 15–25 fps.
            capture.keepOverride = negotiation != TransientPortrait;
        }
        deliverSample(capture, other);
        deliverSample(capture, wanted); // May arrive before startRunning returns.
        assert(atomic_load(&delegate->frames) == 0);
    };

    dispatch_queue_t queue = dispatch_queue_create("test.capture", DISPATCH_QUEUE_SERIAL);
    FormatLock lock = {requested, report, width, height, (int)nominalFPS, 0, false, 0};
    NSString *error = startCapture((id)camera, (id)camera, (id)wanted, duration,
                                   (id)camera, delegate, queue, keepRunning, &lock);
    assert(camera.running && !camera.locked);
    assert(camera.formatWrites == (negotiation == AlreadyLocked ? 0 :
                                   negotiation == SelectedFormat ? 1 : 2));
    assert(!error);
    if (negotiation == OnlyOppositeOrientation || negotiation == AlreadyLocked) {
        assert(delivered.count == 0);
        deliverSample(camera, wanted);
        assert(delivered.count == 0);
        deliverSample(camera, other);
        assert(delivered.count == 1 && delivered.fps == 25);
        assert(delivered.width == (size_t)height && delivered.height == (size_t)width);
        return;
    }
    assert(width > 0 && height > 0);
    int retained = negotiation == SelectedFormat ? 1 : 0;
    assert(delivered.count == retained);
    if (retained) {
        assert(delivered.width == (size_t)width && delivered.height == (size_t)height);
        assert(delivered.fps == nominalFPS);
    }
    deliverSample(camera, other); // stale buffer queued before negotiation settled
    assert(delivered.count == retained);
    deliverSample(camera, wanted);
    assert(delivered.count == retained + 1);
    assert(delivered.width == (size_t)width && delivered.height == (size_t)height);
    assert(delivered.fps == (negotiation == OnlyLowerRate ? 25 : nominalFPS));

    // A second client opens the camera twice, for its preview and again at join.
    // A lone stale buffer must never replace a live image, even after a switch.
    if (negotiation != SelectedFormat) return;
    TestFormat *smaller = [[TestFormat alloc] initWithWidth:16 height:9];
    for (TestFormat *next in @[other, wanted, other, smaller]) {
        int before = delivered.count;
        deliverSample(camera, next);
        assert(delivered.count == before);
        deliverSample(camera, next);
        CMVideoDimensions size = CMVideoFormatDescriptionGetDimensions(next.formatDescription);
        assert(delivered.count == before + 1);
        assert(delivered.width == (size_t)size.width && delivered.height == (size_t)size.height);
    }
    assert(camera.formatWrites == 1);

    if (nominalFPS == 60) {
        // Change just the rate, then rotate the gimbal and withhold all samples
        // for 2.6 s. The session must survive both transitions without rewrites.
        Delivered *live = &delivered;
        __block int ticks = 0;
        onTick = ^{
            switch (++ticks) {
                case 1:
                    camera.activeVideoMinFrameDuration = CMTimeMake(1, 30);
                    break;
                case 2:
                    deliverSample(camera, smaller);
                    assert(live->fps == 30);
                    [camera overrideFormat:other];
                    break;
                case 54:
                    deliverSample(camera, other);
                    deliverSample(camera, other);
                    assert(live->fps == 25 && live->width == 18 && live->height == 32);
                    camera.suspended = YES;
                    break;
            }
        };
        bool retryable = false;
        error = monitorCapture((id)camera, delegate, keepRunning, &retryable, &lock);
        onTick = nil;
        assert(error && retryable && ticks == 54 && camera.formatWrites == 1);
        camera.suspended = NO;
        // With no further transitions, real silence should trigger fast recovery.
        double stalledAt = uptime;
        error = monitorCapture((id)camera, delegate, keepRunning, &retryable, &lock);
        assert(error && retryable && uptime - stalledAt < 2.0);
    }
}

static void checkFormatLock(Negotiation negotiation) {
    TestFormat *wanted = [[TestFormat alloc] initWithWidth:32 height:18];
    TestCapture *camera = [TestCapture new];
    camera.connected = YES;
    camera.lockedByOtherClient = negotiation == AlreadyLocked;
    if (camera.lockedByOtherClient) [camera overrideFormat:wanted];
    __weak TestCapture *weakCamera = camera;
    camera.whenStarting = ^{
        if (negotiation == OnlyLowerRate) {
            [weakCamera overrideFormat:wanted];
            weakCamera.keepOverride = YES;
        }
        deliverSample(weakCamera, wanted);
    };
    Delivered delivered = {0};
    LinkFrameDelegate *delegate = [LinkFrameDelegate new];
    delegate->context = &delivered;
    delegate->frame = record;
    atomic_init(&delegate->frames, 0);
    atomic_init(&delegate->fps, 0);
    dispatch_queue_t queue = dispatch_queue_create("test.lock", DISPATCH_QUEUE_SERIAL);
    wantLock = true;
    reportedLock = stopRequested = false;
    FormatLock lock = {requested, report, 32, 18, 30, 0, false, 0};
    __block int ticks = 0;
    onTick = ^{
        ++ticks;
        assert(camera.running && reportedLock == camera.locked);
        if (negotiation == SelectedFormat) {
            assert(reportedLock == wantLock);
            if (ticks == 1) wantLock = false;
            if (ticks == 2) wantLock = true;
            if (ticks == 3) stopRequested = true;
        } else if (negotiation == TransientPortrait) {
            // A stall while locked must release ownership before recovery.
            assert(reportedLock);
        } else {
            assert(!reportedLock);
            deliverSample(camera, wanted);
            if (ticks == 4) camera.suspended = YES;
        }
    };
    bool retryable = false;
    NSString *error = runSession((id)camera, (id)camera, (id)wanted, CMTimeMake(1, 30),
                                 (id)camera, delegate, queue, stopping, &retryable, &lock);
    onTick = nil;
    assert(!reportedLock && !camera.locked && !camera.running && delivered.count);
    assert(camera.lockAttempts == (negotiation == SelectedFormat ? 2 : 1));
    assert(camera.formatWrites == (negotiation == AlreadyLocked ? 0 : negotiation == OnlyLowerRate ? 2 : 1));
    assert((error == nil) == (negotiation == SelectedFormat));
    assert(retryable == (negotiation != SelectedFormat));
}

typedef enum {
    ReleasedAfterStartup,
    ReleasedAfterToggle,
    PersistentContention,
    DisabledWhileWaiting,
    RecordingWhileWaiting,
    RecordingEndedAfterRetryWasDue,
    ReopenDuringRecording,
} LockScenario;

static void checkContendedLock(LockScenario scenario) {
    TestFormat *wanted = [[TestFormat alloc] initWithWidth:32 height:18];
    TestFormat *portrait = [[TestFormat alloc] initWithWidth:18 height:32];
    TestCapture *camera = [TestCapture new];
    camera.formats = @[wanted, portrait];
    camera.connected = YES;
    camera.lockedByOtherClient = YES;
    [camera overrideFormat:portrait];
    __weak TestCapture *weakCamera = camera;
    camera.whenStarting = ^{
        if (scenario == ReopenDuringRecording) {
            assert(weakCamera.activeFormat == portrait && nominalFPS((id)weakCamera) == 25);
        }
        deliverSample(weakCamera, portrait);
    };

    Delivered delivered = {0};
    Delivered *live = &delivered;
    LinkFrameDelegate *delegate = [LinkFrameDelegate new];
    delegate->context = live;
    delegate->frame = record;
    atomic_init(&delegate->frames, 0);
    atomic_init(&delegate->fps, 0);
    dispatch_queue_t queue = dispatch_queue_create("test.contention", DISPATCH_QUEUE_SERIAL);
    wantLock = scenario != ReleasedAfterToggle;
    recording = reportedLock = stopRequested = false;
    FormatLock lock = {requested, report, 32, 18, 30, 0, false, 0};
    if (scenario == ReopenDuringRecording) {
        // The shared portrait feed stalled and the other app released the camera.
        recording = true;
        lock.recordingWidth = 18;
        lock.recordingHeight = 32;
        lock.recordingFPS = 25;
        camera.lockedByOtherClient = NO;
    }
    __block int ticks = 0;
    onTick = ^{
        ++ticks;
        assert(camera.running && reportedLock == camera.locked);
        deliverSample(camera, camera.activeFormat);
        if (ticks == 1) {
            assert(live->width == 18 && live->fps == 25 && !reportedLock);
            wantLock = scenario != DisabledWhileWaiting;
            recording = scenario == RecordingWhileWaiting || scenario == ReopenDuringRecording ||
                        scenario == RecordingEndedAfterRetryWasDue;
        }
        if (ticks == 4) {
            // No busy loop while the other client is configuring its preview.
            assert(camera.lockAttempts == (scenario == ReleasedAfterToggle ? 2 : 1));
        }
        if (ticks == 12 && scenario != PersistentContention) camera.lockedByOtherClient = NO;
        if ((scenario == ReopenDuringRecording || scenario == RecordingEndedAfterRetryWasDue)
            && ticks == 50) {
            assert(camera.lockAttempts == 1);
            assert(!reportedLock && !camera.formatWrites && live->width == 18 && live->fps == 25);
            recording = false;
        }
        if (ticks == 100) {
            if (scenario == ReleasedAfterStartup || scenario == ReleasedAfterToggle ||
                scenario == ReopenDuringRecording || scenario == RecordingEndedAfterRetryWasDue) {
                assert(reportedLock && live->width == 32 && live->fps == 30);
                assert(camera.formatWrites == 1);
            } else {
                assert(!reportedLock && live->width == 18 && live->fps == 25);
                assert(!camera.formatWrites);
                assert(camera.lockAttempts == (scenario == PersistentContention ? 4 : 1));
            }
            stopRequested = true;
        }
    };
    bool retryable = false;
    NSString *error = runSession((id)camera, (id)camera, (id)wanted, CMTimeMake(1, 30),
                                 (id)camera, delegate, queue, stopping, &retryable, &lock);
    onTick = nil;
    assert(!error && !retryable && !reportedLock && !camera.locked && !camera.running);
    assert(delivered.count >= 100);
}

int main(void) {
    @autoreleasepool {
        CMTime fps30 = CMTimeMake(1, 30);
        checkStartup(32, 18, fps30, SelectedFormat);
        checkStartup(32, 18, CMTimeMake(1001, 60000), SelectedFormat);
        checkStartup(18, 32, fps30, SelectedFormat);
        checkStartup(32, 18, fps30, TransientPortrait);
        checkStartup(32, 18, fps30, OnlyLowerRate);
        checkStartup(32, 18, fps30, OnlyOppositeOrientation);
        checkStartup(32, 18, fps30, AlreadyLocked);
        checkFormatLock(SelectedFormat);
        checkFormatLock(AlreadyLocked);
        checkFormatLock(OnlyLowerRate);
        checkFormatLock(TransientPortrait);
        checkContendedLock(ReleasedAfterStartup);
        checkContendedLock(ReleasedAfterToggle);
        checkContendedLock(PersistentContention);
        checkContendedLock(DisabledWhileWaiting);
        checkContendedLock(RecordingWhileWaiting);
        checkContendedLock(ReopenDuringRecording);
        checkContendedLock(RecordingEndedAfterRetryWasDue);
    }
    return 0;
}
