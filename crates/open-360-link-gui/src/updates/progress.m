#import <AppKit/AppKit.h>
#import "progress.h"

static NSPanel *panel;
static NSProgressIndicator *bar;
static NSTextField *detail;

void open360_progress_begin(const char *version) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 408, 116)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        panel.title = @"Open 360 Link";
        panel.releasedWhenClosed = NO;
        panel.hidesOnDeactivate = NO;
        NSTextField *title = [NSTextField labelWithString:
            [NSString stringWithFormat:@"Updating to version %s", version]];
        title.font = [NSFont systemFontOfSize:15 weight:NSFontWeightSemibold];
        title.frame = NSMakeRect(22, 75, 364, 21);
        detail = [NSTextField labelWithString:@"Preparing update…"];
        detail.textColor = NSColor.secondaryLabelColor;
        detail.frame = NSMakeRect(22, 20, 364, 19);
        bar = [[NSProgressIndicator alloc] initWithFrame:NSMakeRect(22, 49, 364, 16)];
        bar.maxValue = 1;
        bar.indeterminate = YES;
        [bar startAnimation:nil];
        [panel.contentView addSubview:title];
        [panel.contentView addSubview:bar];
        [panel.contentView addSubview:detail];
        [panel center];
        [panel orderFrontRegardless];
    }
}

void open360_progress_set(const char *stage, double fraction) {
    if (!panel) return;
    @autoreleasepool {
        detail.stringValue = [NSString stringWithUTF8String:stage];
        if (fraction < 0) {
            bar.indeterminate = YES;
            [bar startAnimation:nil];
        } else {
            [bar stopAnimation:nil];
            bar.indeterminate = NO;
            bar.doubleValue = MIN(fraction, 1.0);
        }
    }
}

// Homebrew does its work on a background thread. Sparkle runs its own event loop.
void open360_progress_pump(void) {
    @autoreleasepool {
        NSEvent *event;
        while ((event = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:nil
            inMode:NSDefaultRunLoopMode dequeue:YES])) {
            [NSApp sendEvent:event];
        }
        [NSApp updateWindows];
    }
}

void open360_progress_end(void) {
    @autoreleasepool {
        [panel close];
        panel = nil;
        bar = nil;
        detail = nil;
    }
}
