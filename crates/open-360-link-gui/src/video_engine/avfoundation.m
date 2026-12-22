#import <AVFoundation/AVFoundation.h>
#import <IOKit/IOKitLib.h>
#import <stdatomic.h>

typedef void (*ListCallback)(void *, const char *, uint16_t, uint16_t, uint8_t);
typedef bool (*StopCallback)(void *);
typedef void (*FrameCallback)(void *, const uint8_t *, size_t, size_t, size_t, uint32_t);
typedef bool (*LockRequest)(void *, bool changingFormat);
typedef void (*LockReport)(void *, bool);

// Confined to the session worker. Never unlock another client's configuration.
typedef struct {
    LockRequest requested;
    LockReport report;
    int width, height, fps;
    unsigned attempts;
    bool held;
    double retryAt;
    int recordingWidth, recordingHeight, recordingFPS;
} FormatLock;

static NSNumber *numberProperty(io_service_t device, CFStringRef name) {
    id value = CFBridgingRelease(IORegistryEntryCreateCFProperty(device, name, NULL, 0));
    return [value isKindOfClass:NSNumber.class] ? value : nil;
}

// USB AVFoundation IDs encode the physical location, vendor and product. Join
// to the same USB address nusb reports, including when display names coincide.
void link_av_list(void *context, ListCallback found) {
    @autoreleasepool {
        io_iterator_t iter = IO_OBJECT_NULL;
        if (IOServiceGetMatchingServices(MACH_PORT_NULL,
                                         IOServiceMatching("IOUSBHostDevice"), &iter) != KERN_SUCCESS)
            return;
        io_service_t usb;
        while ((usb = IOIteratorNext(iter))) {
            NSNumber *location = numberProperty(usb, CFSTR("locationID"));
            NSNumber *vid = numberProperty(usb, CFSTR("idVendor"));
            NSNumber *pid = numberProperty(usb, CFSTR("idProduct"));
            NSNumber *address = numberProperty(usb, CFSTR("USB Address"));
            IOObjectRelease(usb);
            if (!location || !vid || !pid || !address)
                continue;
            uint64_t identity = (uint64_t)location.unsignedIntValue << 32
                              | (uint64_t)vid.unsignedShortValue << 16 | pid.unsignedShortValue;
            NSString *uid = [NSString stringWithFormat:@"0x%llx", (unsigned long long)identity];
            AVCaptureDevice *dev = [AVCaptureDevice deviceWithUniqueID:uid];
            if (!dev) {
                uid = [NSString stringWithFormat:@"0x%016llx", (unsigned long long)identity];
                dev = [AVCaptureDevice deviceWithUniqueID:uid];
            }
            if (dev && [dev hasMediaType:AVMediaTypeVideo])
                found(context, dev.uniqueID.UTF8String, vid.unsignedShortValue, pid.unsignedShortValue,
                      address.unsignedCharValue);
        }
        IOObjectRelease(iter);
    }
}

@interface LinkFrameDelegate : NSObject<AVCaptureVideoDataOutputSampleBufferDelegate> {
@public
    void *context;
    FrameCallback frame;
    atomic_uint_fast64_t frames;
    CMVideoDimensions size;
    CMVideoDimensions pendingSize;
    _Atomic(uint32_t) fps;
    id firstPixels;
}
- (void)deliverPixels:(CVPixelBufferRef)pixels;
@end

@implementation LinkFrameDelegate
- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)sample
       fromConnection:(AVCaptureConnection *)connection {
    [self deliverPixels:CMSampleBufferGetImageBuffer(sample)];
}

- (void)deliverPixels:(CVPixelBufferRef)pixels {
    if (!pixels || CVPixelBufferGetPixelFormatType(pixels) != kCVPixelFormatType_32BGRA)
        return;
    size_t width = CVPixelBufferGetWidth(pixels), height = CVPixelBufferGetHeight(pixels);
    if (!width || !height || width > 8192 || height > 8192) return;
    uint32_t rate = atomic_load(&fps);
    if (width != (size_t)size.width || height != (size_t)size.height) {
        if (!rate) return;
        // A single old buffer can arrive after negotiation. Two consecutive
        // buffers of the same new size confirm a live change, even if the
        // shared camera's activeFormat differs from our output dimensions.
        if (width != (size_t)pendingSize.width || height != (size_t)pendingSize.height) {
            pendingSize = (CMVideoDimensions){(int32_t)width, (int32_t)height};
            return;
        }
        size = pendingSize;
    }
    pendingSize = (CMVideoDimensions){0, 0};
    // startRunning can deliver a frame before returning the negotiated rate.
    if (!rate) {
        if (!firstPixels) firstPixels = (__bridge id)pixels;
        return;
    }
    if (CVPixelBufferLockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess)
        return;
    frame(context, CVPixelBufferGetBaseAddress(pixels), width, height,
          CVPixelBufferGetBytesPerRow(pixels), rate);
    atomic_fetch_add(&frames, 1);
    CVPixelBufferUnlockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly);
}
@end

static CMVideoDimensions formatSize(AVCaptureDeviceFormat *format) {
    CMFormatDescriptionRef description = format.formatDescription;
    return description ? CMVideoFormatDescriptionGetDimensions(description) : (CMVideoDimensions){0, 0};
}

// Inspect the selected device without opening an input or changing its active format.
void link_av_formats(const char *uid, void *ctx,
                     void (*found)(void *, uint32_t, uint32_t, double, double, double)) {
    @autoreleasepool {
        AVCaptureDevice *device = [AVCaptureDevice deviceWithUniqueID:[NSString stringWithUTF8String:uid]];
        if (!device.connected) return;
        for (AVCaptureDeviceFormat *format in device.formats) {
            CMVideoDimensions size = formatSize(format);
            if (size.width <= 0 || size.height <= 0) continue;
            for (AVFrameRateRange *range in format.videoSupportedFrameRateRanges)
                found(ctx, size.width, size.height, range.minFrameRate, range.maxFrameRate, 0);
        }
    }
}

static AVCaptureDeviceFormat *bestFormat(AVCaptureDevice *device, int width, int height,
                                         double requestedFPS, CMTime *duration) {
    AVCaptureDeviceFormat *best = nil;
    double lowest = INFINITY;
    for (AVCaptureDeviceFormat *format in device.formats) {
        CMVideoDimensions size = formatSize(format);
        if (size.width <= 0 || size.height <= 0 || (size.width < size.height) != (width < height))
            continue;
        for (AVFrameRateRange *range in format.videoSupportedFrameRateRanges) {
            double rate = fmin(range.maxFrameRate, fmax(range.minFrameRate, requestedFPS));
            if (!isfinite(rate) || rate <= 0)
                continue;
            // Keep the requested output dimensions first, then the closest rate.
            double spatial = fabs(log2((double)size.width / width))
                           + fabs(log2((double)size.height / height));
            double score = spatial * 1000 + fabs(rate - requestedFPS);
            if (score >= lowest)
                continue;
            lowest = score;
            best = format;
            if (rate == range.maxFrameRate)
                *duration = range.minFrameDuration;
            else if (rate == range.minFrameRate)
                *duration = range.maxFrameDuration;
            else
                *duration = CMTimeMake(1, (int32_t)requestedFPS);
        }
    }
    return best;
}

static void applyFormat(AVCaptureDevice *device, AVCaptureDeviceFormat *format, CMTime duration) {
    device.activeFormat = format;
    device.activeVideoMinFrameDuration = duration;
    device.activeVideoMaxFrameDuration = duration;
}

static uint32_t nominalFPS(AVCaptureDevice *device) {
    double rate = 1.0 / CMTimeGetSeconds(device.activeVideoMinFrameDuration);
    return isfinite(rate) && rate >= 1 && rate <= UINT32_MAX ? (uint32_t)llround(rate) : 0;
}

static bool matchesRequest(AVCaptureDevice *device, FormatLock *lock) {
    CMVideoDimensions size = formatSize(device.activeFormat);
    return size.width == lock->width && size.height == lock->height &&
           nominalFPS(device) == (uint32_t)lock->fps &&
           CMTimeCompare(device.activeVideoMinFrameDuration, device.activeVideoMaxFrameDuration) == 0;
}

static void releaseFormat(AVCaptureDevice *device, FormatLock *lock) {
    if (lock->held) {
        lock->held = false;
        [device unlockForConfiguration];
    }
}

static bool contended(NSError *error) {
    return [error.domain isEqualToString:AVFoundationErrorDomain] &&
           error.code == AVErrorDeviceLockedForConfigurationByAnotherProcess;
}

// Retry only a short-lived denial of configuration access. Never repeat a
// format write that the device rejected, or stop the shared stream to retry.
static void recordAttempt(FormatLock *lock, bool busy) {
    static const double delays[] = {0.25, 0.75, 2.0};
    unsigned index = lock->attempts++;
    lock->retryAt = busy && index < sizeof(delays) / sizeof(delays[0])
        ? NSProcessInfo.processInfo.systemUptime + delays[index] : 0;
}

static NSString *startCapture(AVCaptureSession *session, AVCaptureDevice *device,
                              AVCaptureDeviceFormat *format, CMTime duration,
                              AVCaptureVideoDataOutput *output, LinkFrameDelegate *delegate,
                              dispatch_queue_t queue, StopCallback stop, FormatLock *lock) {
    if (stop(delegate->context)) return nil;
    NSError *error = nil;
    BOOL locked = [device lockForConfiguration:&error];
    if (!locked && !contended(error))
        return error.localizedDescription ?: @"Could not select the video format.";

    CMVideoDimensions actual;
    uint32_t fps;
    BOOL corrected;
    @try {
        // A configuration lock held by another client still permits reading
        // its stream. Never write properties or unlock on the other app's behalf.
        // The live feed may have belonged to another client when recording began.
        // On recovery preserve that exact mode, never a nearest-mode fallback.
        BOOL recording = lock->recordingFPS > 0;
        CMVideoDimensions current = formatSize(device.activeFormat);
        BOOL alreadyRecordingMode = recording && current.width == lock->recordingWidth &&
            current.height == lock->recordingHeight && nominalFPS(device) == (uint32_t)lock->recordingFPS;
        if (recording && locked) {
            if (alreadyRecordingMode) {
                format = device.activeFormat;
                duration = device.activeVideoMinFrameDuration;
            } else {
                format = bestFormat(device, lock->recordingWidth, lock->recordingHeight,
                                    lock->recordingFPS, &duration);
                if (!format || formatSize(format).width != lock->recordingWidth ||
                    formatSize(format).height != lock->recordingHeight ||
                    llround(1.0 / CMTimeGetSeconds(duration)) != lock->recordingFPS)
                    format = nil;
            }
        }
        BOOL configure = locked && format;
        CMVideoDimensions target = configure ? formatSize(format) : current;
        if (configure && !alreadyRecordingMode) applyFormat(device, format, duration);
        delegate->size = target;
        [output setSampleBufferDelegate:delegate queue:queue];
        if (stop(delegate->context)) return nil;
        // Hold the lock through start so macOS doesn't open the original Link in
        // the session preset's portrait mode before applying a landscape request.
        [session startRunning];
        if (stop(delegate->context)) return nil;
        if (!session.running) return @"The Link capture session could not start.";
        actual = formatSize(device.activeFormat);
        corrected = configure && (actual.width != target.width || actual.height != target.height ||
                               CMTimeCompare(device.activeVideoMinFrameDuration, duration) != 0 ||
                               CMTimeCompare(device.activeVideoMaxFrameDuration, duration) != 0);
        if (corrected) {
            applyFormat(device, format, duration);
            actual = formatSize(device.activeFormat);
        }
        // Another client can keep the camera in its own orientation even
        // after a restart. Show that stream without changing the saved choice.
        if (actual.width <= 0 || actual.height <= 0)
            return @"The Link did not report a usable video format.";
        fps = nominalFPS(device);
        if (!fps) return @"The Link did not report a usable frame duration.";
        if (lock->requested(delegate->context, false)) {
            lock->held = locked && matchesRequest(device, lock);
            // Defer a conflicting lock request until recording has ended.
            if (!recording || lock->held) recordAttempt(lock, !locked);
        }
    } @finally {
        if (locked && !lock->held) [device unlockForConfiguration];
    }

    // The delegate owns these fields on its serial queue after attachment.
    // A buffer from a superseded format must never be the first live frame.
    dispatch_sync(queue, ^{
        delegate->size = actual;
        atomic_store(&delegate->fps, fps);
        if (!corrected && delegate->firstPixels && !stop(delegate->context))
            [delegate deliverPixels:(__bridge CVPixelBufferRef)delegate->firstPixels];
        delegate->firstPixels = nil;
    });
    return nil;
}

static void tryFormatLock(AVCaptureDevice *device, void *context, FormatLock *lock) {
    // A recording temporarily prevents format changes. Leave a due retry
    // pending until we can actually acquire and apply the requested format.
    if (!lock->requested(context, true)) return;
    lock->retryAt = 0;
    NSError *error = nil;
    lock->held = [device lockForConfiguration:&error];
    if (!lock->held || matchesRequest(device, lock)) {
        recordAttempt(lock, !lock->held && contended(error));
        return;
    }

    CMTime duration = kCMTimeInvalid;
    AVCaptureDeviceFormat *format = bestFormat(device, lock->width, lock->height,
                                               lock->fps, &duration);
    // Recording may have started while waiting for configuration access.
    if (!lock->requested(context, true)) {
        releaseFormat(device, lock);
        lock->retryAt = NSProcessInfo.processInfo.systemUptime;
        return;
    }
    recordAttempt(lock, false);
    if (format && formatSize(format).width == lock->width &&
        formatSize(format).height == lock->height &&
        llround(1.0 / CMTimeGetSeconds(duration)) == lock->fps)
        applyFormat(device, format, duration);
}

static void updateFormatLock(AVCaptureDevice *device, void *context, FormatLock *lock) {
    bool wanted = lock->requested(context, false);
    if (!wanted) {
        lock->attempts = 0;
        lock->retryAt = 0;
    } else if (!lock->attempts ||
               (lock->retryAt && NSProcessInfo.processInfo.systemUptime >= lock->retryAt)) {
        tryFormatLock(device, context, lock);
    }
    if (lock->held && (!wanted || !matchesRequest(device, lock)))
        releaseFormat(device, lock);
    lock->report(context, lock->held);
}

static NSString *monitorCapture(AVCaptureDevice *device, LinkFrameDelegate *delegate,
                                StopCallback stop, bool *retryable, FormatLock *lock) {
    uint64_t last = 0;
    double changedAt = NSProcessInfo.processInfo.systemUptime;
    double settlingUntil = 0;
    CMVideoDimensions active = formatSize(device.activeFormat);
    while (!stop(delegate->context)) {
        @autoreleasepool {
            if (!device.connected) return @"The selected Link was disconnected.";
            if (device.suspended) {
                *retryable = true;
                return @"The selected Link is suspended.";
            }
            updateFormatLock(device, delegate->context, lock);
            // Read the nominal rate off the sample queue. A shared client can
            // change only the frame duration, with no change in dimensions.
            uint32_t fps = nominalFPS(device);
            if (fps) atomic_store(&delegate->fps, fps);
            uint64_t count = atomic_load(&delegate->frames);
            double now = NSProcessInfo.processInfo.systemUptime;
            CMVideoDimensions current = formatSize(device.activeFormat);
            if (current.width != active.width || current.height != active.height) {
                // The original Link reports the new format before rotating.
                // Returning to landscape can take over 2.5s without a buffer.
                settlingUntil = now + 4.0;
                active = current;
            }
            if (count != last) {
                last = count;
                changedAt = now;
            }
            // A session can stop and resume automatically during interruption.
            // Keep the cold-start timeout as a ceiling even if formats flap.
            double elapsed = now - changedAt;
            if (elapsed >= 6.0 || (count && now >= settlingUntil &&
                                   elapsed >= (fps == 1 ? 2.0 : 1.0))) {
                *retryable = true;
                return @"The selected Link stopped delivering frames.";
            }
            [NSThread sleepForTimeInterval:0.05];
        }
    }
    return nil;
}

static NSString *runSession(AVCaptureSession *session, AVCaptureDevice *device,
                            AVCaptureDeviceFormat *format, CMTime duration,
                            AVCaptureVideoDataOutput *output, LinkFrameDelegate *delegate,
                            dispatch_queue_t queue, StopCallback stop, bool *retryable,
                            FormatLock *lock) {
    @try {
        NSString *failure = startCapture(session, device, format, duration, output, delegate,
                                         queue, stop, lock);
        if (failure) {
            *retryable = device.connected;
            return failure;
        }
        return monitorCapture(device, delegate, stop, retryable, lock);
    } @finally {
        releaseFormat(device, lock);
        lock->report(delegate->context, false);
        [output setSampleBufferDelegate:nil queue:NULL];
        [session stopRunning];
        // All callbacks must end before the Rust context goes out of scope.
        dispatch_sync(queue, ^{});
    }
}

static NSString *capture(NSString *uid, void *context, StopCallback stop, FrameCallback frame,
                         bool *retryable, FormatLock *lock) {
    if (stop(context))
        return nil;
    AVCaptureDevice *device = [AVCaptureDevice deviceWithUniqueID:uid];
    if (!device || !device.connected)
        return @"The selected Link was disconnected.";
    if (device.suspended) {
        *retryable = true;
        return @"The selected Link is suspended.";
    }
    AVAuthorizationStatus authorization =
        [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
    if (authorization == AVAuthorizationStatusDenied || authorization == AVAuthorizationStatusRestricted)
        return @"Allow camera access for Open 360 Link in Privacy & Security.";
    if (authorization == AVAuthorizationStatusNotDetermined) {
        dispatch_semaphore_t answer = dispatch_semaphore_create(0);
        __block BOOL granted = NO;
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL allowed) {
            granted = allowed;
            dispatch_semaphore_signal(answer);
        }];
        while (dispatch_semaphore_wait(answer, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 5)))
            if (stop(context)) return nil;
        if (!granted) return @"Allow camera access for Open 360 Link in Privacy & Security.";
    }

    NSError *error = nil;
    AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:&error];
    if (!input) {
        *retryable = device.connected &&
                     error.code != AVErrorApplicationIsNotAuthorizedToUseDevice;
        return error.localizedDescription ?: @"Could not open the selected Link.";
    }
    AVCaptureSession *session = [[AVCaptureSession alloc] init];
    AVCaptureVideoDataOutput *output = [[AVCaptureVideoDataOutput alloc] init];
    output.alwaysDiscardsLateVideoFrames = YES;
    output.videoSettings = @{(id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)};
    LinkFrameDelegate *delegate = [[LinkFrameDelegate alloc] init];
    delegate->context = context;
    delegate->frame = frame;
    atomic_init(&delegate->frames, 0);
    atomic_init(&delegate->fps, 0);
    dispatch_queue_t queue = dispatch_queue_create("org.gimbaldesk.link.video", DISPATCH_QUEUE_SERIAL);
    [session beginConfiguration];
    @try {
        if (![session canAddInput:input]) {
            *retryable = true;
            return @"The selected Link is busy.";
        }
        [session addInput:input];
        if (![session canAddOutput:output]) return @"The Link cannot deliver video frames.";
        [session addOutput:output];
    } @finally {
        [session commitConfiguration];
    }
    CMTime duration = kCMTimeInvalid;
    AVCaptureDeviceFormat *format = bestFormat(device, lock->width, lock->height, lock->fps, &duration);
    if (!format && !lock->recordingFPS) return @"The selected Link does not offer a video format in this orientation.";
    return runSession(session, device, format, duration, output, delegate, queue, stop, retryable, lock);
}

bool link_av_capture(const char *uid, int width, int height, int fps,
                     int recordingWidth, int recordingHeight, int recordingFPS, void *context,
                     StopCallback stop, FrameCallback frame, LockRequest requested,
                     LockReport report, char *error, size_t capacity) {
    @autoreleasepool {
        NSString *failure;
        bool retryable = false;
        @try {
            FormatLock lock = {requested, report, width, height, fps, 0, false, 0,
                               recordingWidth, recordingHeight, recordingFPS};
            failure = capture([NSString stringWithUTF8String:uid], context, stop, frame,
                              &retryable, &lock);
        } @catch (NSException *exception) {
            retryable = false;
            failure = exception.reason ?: @"Could not start Link video.";
        }
        snprintf(error, capacity, "%s", failure ? failure.UTF8String : "");
        return retryable && !stop(context);
    }
}
