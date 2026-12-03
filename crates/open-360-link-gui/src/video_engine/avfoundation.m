#import <AVFoundation/AVFoundation.h>
#import <IOKit/IOKitLib.h>
#import <stdatomic.h>

typedef void (*ListCallback)(void *, const char *, uint16_t, uint16_t, uint8_t);
typedef bool (*StopCallback)(void *);
typedef void (*FrameCallback)(void *, const uint8_t *, size_t, size_t, size_t, uint32_t);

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
    uint32_t fps;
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
    if (!pixels || CVPixelBufferGetPixelFormatType(pixels) != kCVPixelFormatType_32BGRA ||
        CVPixelBufferGetWidth(pixels) != (size_t)size.width ||
        CVPixelBufferGetHeight(pixels) != (size_t)size.height)
        return;
    // startRunning can deliver a frame before returning the negotiated rate.
    if (!fps) {
        if (!firstPixels) firstPixels = (__bridge id)pixels;
        return;
    }
    if (CVPixelBufferLockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess)
        return;
    frame(context, CVPixelBufferGetBaseAddress(pixels), CVPixelBufferGetWidth(pixels),
          CVPixelBufferGetHeight(pixels), CVPixelBufferGetBytesPerRow(pixels), fps);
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

static NSString *startCapture(AVCaptureSession *session, AVCaptureDevice *device,
                              AVCaptureDeviceFormat *format, CMTime duration,
                              AVCaptureVideoDataOutput *output, LinkFrameDelegate *delegate,
                              dispatch_queue_t queue, StopCallback stop) {
    if (stop(delegate->context)) return nil;
    CMVideoDimensions target = formatSize(format);
    NSError *error = nil;
    if (![device lockForConfiguration:&error])
        return error.localizedDescription ?: @"Could not select the video format.";

    CMVideoDimensions actual;
    uint32_t fps;
    BOOL corrected;
    @try {
        applyFormat(device, format, duration);
        delegate->size = target;
        [output setSampleBufferDelegate:delegate queue:queue];
        if (stop(delegate->context)) return nil;
        // Hold the lock through start so macOS doesn't open the original Link in
        // the session preset's portrait mode before applying a landscape request.
        [session startRunning];
        if (stop(delegate->context)) return nil;
        if (!session.running) return @"The Link capture session could not start.";
        actual = formatSize(device.activeFormat);
        corrected = actual.width != target.width || actual.height != target.height ||
                    CMTimeCompare(device.activeVideoMinFrameDuration, duration) != 0 ||
                    CMTimeCompare(device.activeVideoMaxFrameDuration, duration) != 0;
        if (corrected) {
            applyFormat(device, format, duration);
            actual = formatSize(device.activeFormat);
        }
        if (actual.width <= 0 || actual.height <= 0 ||
            (actual.width < actual.height) != (target.width < target.height))
            return @"The Link could not start in the selected orientation.";
        // As before, report the negotiated nominal rate even if the device
        // permits a range of durations. The recorder needs one stable rate.
        double rate = 1.0 / CMTimeGetSeconds(device.activeVideoMinFrameDuration);
        if (!isfinite(rate) || rate < 1 || rate > UINT32_MAX)
            return @"The Link did not report a usable frame duration.";
        fps = (uint32_t)llround(rate);
    } @finally {
        [device unlockForConfiguration];
    }

    // The delegate owns these fields on its serial queue after attachment.
    // A buffer from a superseded format must never be the first live frame.
    dispatch_sync(queue, ^{
        delegate->size = actual;
        delegate->fps = fps;
        if (!corrected && delegate->firstPixels && !stop(delegate->context))
            [delegate deliverPixels:(__bridge CVPixelBufferRef)delegate->firstPixels];
        delegate->firstPixels = nil;
    });
    return nil;
}

static NSString *capture(NSString *uid, int width, int height, int requestedFPS, void *context,
                         StopCallback stop, FrameCallback frame) {
    if (stop(context))
        return nil;
    AVCaptureDevice *device = [AVCaptureDevice deviceWithUniqueID:uid];
    if (!device || !device.connected)
        return @"The selected Link was disconnected.";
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
    if (!input) return error.localizedDescription ?: @"Could not open the selected Link.";
    AVCaptureSession *session = [[AVCaptureSession alloc] init];
    AVCaptureVideoDataOutput *output = [[AVCaptureVideoDataOutput alloc] init];
    output.alwaysDiscardsLateVideoFrames = YES;
    output.videoSettings = @{(id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)};
    LinkFrameDelegate *delegate = [[LinkFrameDelegate alloc] init];
    delegate->context = context;
    delegate->frame = frame;
    atomic_init(&delegate->frames, 0);
    dispatch_queue_t queue = dispatch_queue_create("org.gimbaldesk.link.video", DISPATCH_QUEUE_SERIAL);
    [session beginConfiguration];
    @try {
        if (![session canAddInput:input]) return @"The selected Link is busy.";
        [session addInput:input];
        if (![session canAddOutput:output]) return @"The Link cannot deliver video frames.";
        [session addOutput:output];
    } @finally {
        [session commitConfiguration];
    }
    CMTime duration = kCMTimeInvalid;
    AVCaptureDeviceFormat *format = bestFormat(device, width, height, requestedFPS, &duration);
    if (!format) return @"The selected Link does not offer a video format in this orientation.";
    NSString *failure = nil;
    @try {
        failure = startCapture(session, device, format, duration, output, delegate, queue, stop);
        if (failure || stop(context)) return failure;
        uint64_t last = 0;
        double changedAt = NSProcessInfo.processInfo.systemUptime;
        while (!stop(context)) {
            uint64_t count = atomic_load(&delegate->frames);
            double now = NSProcessInfo.processInfo.systemUptime;
            if (count != last) {
                last = count;
                changedAt = now;
            }
            if (!device.connected || !session.running || now - changedAt > 6.0) {
                failure = device.connected ? @"The selected Link stopped delivering frames."
                                           : @"The selected Link was disconnected.";
                break;
            }
            [NSThread sleepForTimeInterval:0.05];
        }
    } @finally {
        [output setSampleBufferDelegate:nil queue:NULL];
        [session stopRunning];
        // All callbacks must end before the Rust context goes out of scope.
        dispatch_sync(queue, ^{});
    }
    return failure;
}

void link_av_capture(const char *uid, int width, int height, int fps, void *context,
                     StopCallback stop, FrameCallback frame, char *error, size_t capacity) {
    @autoreleasepool {
        NSString *failure;
        @try {
            failure = capture([NSString stringWithUTF8String:uid], width, height, fps,
                              context, stop, frame);
        } @catch (NSException *exception) {
            failure = exception.reason ?: @"Could not start Link video.";
        }
        snprintf(error, capacity, "%s", failure ? failure.UTF8String : "");
    }
}
