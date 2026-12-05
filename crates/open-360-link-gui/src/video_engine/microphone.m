#import <AVFoundation/AVFoundation.h>
#import <IOKit/IOKitLib.h>
#import <stdatomic.h>

typedef bool (*StopCallback)(void *);
typedef bool (*SamplesCallback)(void *, const uint8_t *, size_t, int64_t, uint64_t);
typedef void (*DeviceCallback)(void *, const char *, const char *);

static NSString *checkMicrophonePermission(bool request) {
    if (![NSBundle.mainBundle objectForInfoDictionaryKey:@"NSMicrophoneUsageDescription"])
        return @"Launch the macOS app bundle to record microphone audio.";
    AVAuthorizationStatus authorization =
        [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    if (authorization == AVAuthorizationStatusAuthorized) return nil;
    if (request && authorization == AVAuthorizationStatusNotDetermined) {
        dispatch_semaphore_t answer = dispatch_semaphore_create(0);
        __block BOOL granted = NO;
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL allowed) {
            granted = allowed;
            dispatch_semaphore_signal(answer);
        }];
        dispatch_semaphore_wait(answer, DISPATCH_TIME_FOREVER);
        if (granted) return nil;
    }
    return @"Allow microphone access for Open 360 Link in Privacy & Security.";
}

static void reportError(NSString *reason, char *error, size_t capacity) {
    if (reason && capacity) snprintf(error, capacity, "%s", reason.UTF8String);
}

void link_av_microphone_permission(bool request, char *error, size_t capacity) {
    @autoreleasepool {
        @try {
            reportError(checkMicrophonePermission(request), error, capacity);
        } @catch (NSException *exception) {
            reportError(exception.reason ?: @"Could not check microphone access.", error, capacity);
        }
    }
}

static AVCaptureDevice *audioDeviceWithUID(NSString *uid) {
    if (!uid.length) return nil;
    AVCaptureDevice *device = [AVCaptureDevice deviceWithUniqueID:uid];
    return device.connected && [device hasMediaType:AVMediaTypeAudio] ? device : nil;
}

static id registryProperty(io_service_t service, CFStringRef key, Class type) {
    id value = CFBridgingRelease(IORegistryEntryCreateCFProperty(service, key, NULL, 0));
    return [value isKindOfClass:type] ? value : nil;
}

static AVCaptureDevice *cameraMicrophone(NSString *cameraUID, bool *ambiguous) {
    io_iterator_t engines = IO_OBJECT_NULL;
    if (IOServiceGetMatchingServices(MACH_PORT_NULL, IOServiceMatching("IOAudioEngine"),
                                     &engines) != KERN_SUCCESS)
        return nil;
    AVCaptureDevice *result = nil;
    io_service_t engine;
    while ((engine = IOIteratorNext(engines))) {
        NSNumber *location = registryProperty(engine, CFSTR("locationID"), NSNumber.class);
        NSNumber *vid = registryProperty(engine, CFSTR("idVendor"), NSNumber.class);
        NSNumber *pid = registryProperty(engine, CFSTR("idProduct"), NSNumber.class);
        NSString *uid = registryProperty(engine, CFSTR("IOAudioEngineGlobalUniqueID"), NSString.class);
        IOObjectRelease(engine);
        if (!location || !vid || !pid || !uid) continue;

        // The AVCapture video UID in link_av_list uses this physical USB identity.
        uint64_t identity = (uint64_t)location.unsignedIntValue << 32
                          | (uint64_t)vid.unsignedShortValue << 16 | pid.unsignedShortValue;
        if (![cameraUID isEqualToString:[NSString stringWithFormat:@"0x%llx", (unsigned long long)identity]] &&
            ![cameraUID isEqualToString:[NSString stringWithFormat:@"0x%016llx", (unsigned long long)identity]])
            continue;
        AVCaptureDevice *device = audioDeviceWithUID(uid);
        if (!device) continue;
        if (result && ![result.uniqueID isEqualToString:device.uniqueID]) {
            *ambiguous = true;
            result = nil;
            break;
        }
        result = device;
    }
    IOObjectRelease(engines);
    return result;
}

void link_av_list_microphones(void *context, DeviceCallback found) {
    @autoreleasepool {
        @try {
            AVCaptureDeviceType type;
            if (@available(macOS 14.0, *)) {
                type = AVCaptureDeviceTypeMicrophone;
            } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
                type = AVCaptureDeviceTypeBuiltInMicrophone;
#pragma clang diagnostic pop
            }
            AVCaptureDeviceDiscoverySession *session =
                [AVCaptureDeviceDiscoverySession discoverySessionWithDeviceTypes:@[type]
                                                                       mediaType:AVMediaTypeAudio
                                                                        position:AVCaptureDevicePositionUnspecified];
            for (AVCaptureDevice *device in session.devices) {
                if (device.connected)
                    found(context, device.uniqueID.UTF8String, device.localizedName.UTF8String);
            }
        } @catch (NSException *exception) {
            NSLog(@"Could not list microphone inputs: %@", exception.reason);
        }
    }
}

void link_av_resolve_microphone(const char *cameraUID, const char *manualUID, void *context,
                               DeviceCallback found, char *error, size_t capacity) {
    @autoreleasepool {
        @try {
            AVCaptureDevice *device;
            NSString *failure;
            if (cameraUID) {
                bool ambiguous = false;
                device = cameraMicrophone([NSString stringWithUTF8String:cameraUID], &ambiguous);
                failure = ambiguous ? @"Multiple microphones match this camera. Select one manually."
                                    : @"This camera has no available microphone. Choose another input in App settings.";
            } else if (manualUID) {
                device = audioDeviceWithUID([NSString stringWithUTF8String:manualUID]);
                failure = @"The selected microphone is disconnected. Choose another input in App settings.";
            } else {
                device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeAudio];
                failure = @"No default microphone is available. Check macOS Sound settings.";
            }
            if (device.connected) {
                found(context, device.uniqueID.UTF8String, device.localizedName.UTF8String);
            } else {
                reportError(failure, error, capacity);
            }
        } @catch (NSException *exception) {
            reportError(exception.reason ?: @"Could not resolve the microphone input.", error, capacity);
        }
    }
}

@interface LinkMicrophoneDelegate : NSObject<AVCaptureAudioDataOutputSampleBufferDelegate> {
@public
    void *context;
    StopCallback stopped;
    SamplesCallback samples;
    uint32_t sampleRate;
    __weak AVCaptureSession *session;
    atomic_uint_fast64_t delivered;
    atomic_bool failed;
    NSMutableData *pcm;
}
@end

@implementation LinkMicrophoneDelegate
- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)sample
       fromConnection:(AVCaptureConnection *)connection {
    if (stopped(context) || atomic_load(&failed)) return;
    CMItemCount count = CMSampleBufferGetNumSamples(sample);
    if (count <= 0 || count > sampleRate) return;
    CMFormatDescriptionRef description = CMSampleBufferGetFormatDescription(sample);
    const AudioStreamBasicDescription *format =
        description ? CMAudioFormatDescriptionGetStreamBasicDescription(description) : NULL;
    if (!format || format->mFormatID != kAudioFormatLinearPCM ||
        !(format->mFormatFlags & kAudioFormatFlagIsSignedInteger) ||
        (format->mFormatFlags & kAudioFormatFlagIsBigEndian) ||
        format->mChannelsPerFrame != 1 || format->mBitsPerChannel != 16 ||
        format->mBytesPerFrame != sizeof(int16_t) || format->mSampleRate != sampleRate) {
        atomic_store(&failed, true);
        return;
    }

    pcm.length = count * sizeof(int16_t);
    AudioBufferList buffers = {
        .mNumberBuffers = 1,
        .mBuffers = {{ .mNumberChannels = 1, .mDataByteSize = (uint32_t)pcm.length,
                       .mData = pcm.mutableBytes }},
    };
    if (CMSampleBufferCopyPCMDataIntoAudioBufferList(sample, 0, (int32_t)count, &buffers) != noErr) {
        atomic_store(&failed, true);
        return;
    }

    CMClockRef host = CMClockGetHostTimeClock();
    CMTime now = CMClockGetTime(host);
    CMTime pts = CMSampleBufferGetPresentationTimeStamp(sample);
    CMClockRef source = NULL;
    if (@available(macOS 12.3, *)) {
        source = session.synchronizationClock;
    }
    CMTime stamp = source ? CMSyncConvertTime(pts, source, host) : kCMTimeInvalid;
    CMTime age = CMTimeSubtract(now, stamp);
    CMTime duration = CMTimeMake(count, sampleRate);
    if (!CMTIME_IS_NUMERIC(age) || CMTimeCompare(age, kCMTimeZero) < 0 ||
        CMTimeCompare(age, CMTimeMake(10, 1)) > 0) {
        age = duration;
    }
    int64_t timestampNs = CMTIME_IS_NUMERIC(pts)
        ? CMTimeConvertScale(pts, NSEC_PER_SEC, kCMTimeRoundingMethod_Default).value : INT64_MIN;
    uint64_t ageNs = CMTimeConvertScale(age, NSEC_PER_SEC, kCMTimeRoundingMethod_Default).value;
    if (samples(context, pcm.bytes, count, timestampNs, ageNs)) {
        atomic_fetch_add(&delivered, 1);
    } else {
        atomic_store(&failed, true);
    }
}
@end

static NSString *captureMicrophone(const char *uid, void *context, uint32_t sampleRate, StopCallback stopped,
                                   SamplesCallback samples) {
    if (stopped(context)) return nil;
    NSString *accessError = checkMicrophonePermission(false);
    if (accessError) return accessError;
    if (stopped(context)) return nil;

    AVCaptureDevice *device = audioDeviceWithUID([NSString stringWithUTF8String:uid]);
    if (!device) return @"The selected microphone is disconnected.";
    NSError *error = nil;
    AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:&error];
    if (!input) return error.localizedDescription ?: @"Could not open the selected microphone.";

    AVCaptureSession *session = [[AVCaptureSession alloc] init];
    AVCaptureAudioDataOutput *output = [[AVCaptureAudioDataOutput alloc] init];
    output.audioSettings = @{
        AVFormatIDKey: @(kAudioFormatLinearPCM),
        AVSampleRateKey: @(sampleRate),
        AVNumberOfChannelsKey: @1,
        AVLinearPCMBitDepthKey: @16,
        AVLinearPCMIsFloatKey: @NO,
        AVLinearPCMIsBigEndianKey: @NO,
        AVLinearPCMIsNonInterleaved: @NO,
    };
    if (![session canAddInput:input]) return @"The microphone is busy.";
    [session addInput:input];
    if (![session canAddOutput:output]) return @"The microphone cannot deliver audio.";
    [session addOutput:output];

    LinkMicrophoneDelegate *delegate = [[LinkMicrophoneDelegate alloc] init];
    delegate->context = context;
    delegate->stopped = stopped;
    delegate->samples = samples;
    delegate->sampleRate = sampleRate;
    delegate->session = session;
    delegate->pcm = [[NSMutableData alloc] init];
    atomic_init(&delegate->delivered, 0);
    atomic_init(&delegate->failed, false);
    dispatch_queue_t queue = dispatch_queue_create("org.gimbaldesk.link.microphone", DISPATCH_QUEUE_SERIAL);
    [output setSampleBufferDelegate:delegate queue:queue];
    @try {
        if (stopped(context)) return nil;
        [session startRunning];
        uint64_t last = 0;
        double lastAt = NSProcessInfo.processInfo.systemUptime;
        while (!stopped(context)) {
            if (atomic_load(&delegate->failed)) return @"The microphone stopped delivering usable audio.";
            if (!device.connected) return @"The microphone disconnected.";
            if (!session.running) return @"The microphone session stopped.";
            uint64_t count = atomic_load(&delegate->delivered);
            double now = NSProcessInfo.processInfo.systemUptime;
            if (last != count) {
                last = count;
                lastAt = now;
            }
            if (now - lastAt > 2.0) return @"The microphone sent no audio. Check macOS Sound settings.";
            [NSThread sleepForTimeInterval:0.05];
        }
    } @finally {
        [output setSampleBufferDelegate:nil queue:NULL];
        @try {
            if (session.running) [session stopRunning];
        } @finally {
            dispatch_sync(queue, ^{});
        }
    }
    return nil;
}

void link_av_microphone(const char *uid, void *context, uint32_t sampleRate, StopCallback stopped,
                        SamplesCallback samples, char *error, size_t capacity) {
    @autoreleasepool {
        NSString *failure;
        @try {
            failure = captureMicrophone(uid, context, sampleRate, stopped, samples);
        } @catch (NSException *exception) {
            failure = exception.reason ?: @"Could not start the microphone.";
        }
        reportError(failure, error, capacity);
    }
}
