// Disposable app for check-scene-launch.sh. Never activates or opens documents.
#import <AppKit/AppKit.h>
#import <unistd.h>

@interface SceneFixtureDelegate : NSObject <NSApplicationDelegate>
@property(copy) void (^reopen)(void);
@end

@implementation SceneFixtureDelegate
- (BOOL)applicationShouldHandleReopen:(NSApplication *)app hasVisibleWindows:(BOOL)visible {
    if (visible && self.reopen) self.reopen();
    return NO;
}
@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app finishLaunching];
        NSNumber *display = [NSBundle.mainBundle objectForInfoDictionaryKey:@"AMSpaceFixtureDisplay"];
        NSScreen *screen = nil;
        for (NSScreen *candidate in NSScreen.screens) {
            if ([candidate.deviceDescription[@"NSScreenNumber"] isEqual:display]) {
                screen = candidate;
                break;
            }
        }
        if (!screen) return 1;
        NSURL *pidFile = [[NSBundle.mainBundle.bundleURL URLByDeletingLastPathComponent]
                            URLByAppendingPathComponent:@"fixture.pid"];
        if (![[NSString stringWithFormat:@"%d", getpid()] writeToURL:pidFile atomically:YES
                    encoding:NSUTF8StringEncoding error:NULL]) return 1;
        NSMutableArray<NSWindow *> *windows = [NSMutableArray array];
        NSRect area = screen.visibleFrame;
        void (^createWindow)(NSUInteger) = ^(NSUInteger i) {
            NSRect content = NSMakeRect(NSMinX(area) + 100 + 30 * i, NSMinY(area) + 100, 360, 250);
            NSWindow *window = [[NSWindow alloc] initWithContentRect:content
                styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable |
                          NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable
                backing:NSBackingStoreBuffered defer:NO];
            window.releasedWhenClosed = NO;
            window.tabbingMode = NSWindowTabbingModeDisallowed;
            window.level = NSFloatingWindowLevel;
            window.title = i < 2 ? @"AMSpace fixture pair" :
                [NSString stringWithFormat:@"AMSpace fixture %lu", (unsigned long)i + 1];
            [windows addObject:window];
            [window orderFrontRegardless];
            [window setFrame:[window frameRectForContentRect:content] display:YES];
        };
        __attribute__((objc_precise_lifetime)) SceneFixtureDelegate *delegate = [SceneFixtureDelegate new];
        delegate.reopen = ^{
            if (windows.count == 3) createWindow(3);
        };
        app.delegate = delegate;
        for (NSUInteger i = 0; i < 3; i++) {
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)i * NSEC_PER_SEC),
                           dispatch_get_main_queue(), ^{ createWindow(i); });
        }
        NSURL *directory = NSBundle.mainBundle.bundleURL.URLByDeletingLastPathComponent;
        NSURL *hideRequest = [directory URLByAppendingPathComponent:@"hide"];
        NSURL *minimizeRequest = [directory URLByAppendingPathComponent:@"minimize"];
        [NSTimer scheduledTimerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *timer) {
            NSFileManager *files = NSFileManager.defaultManager;
            if ([files removeItemAtURL:hideRequest error:NULL]) [app hide:nil];
            if ([files removeItemAtURL:minimizeRequest error:NULL]) {
                [windows.lastObject miniaturize:nil];
                [timer invalidate];
            }
        }];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 45 * NSEC_PER_SEC),
                       dispatch_get_main_queue(), ^{ [app terminate:nil]; });
        [app run];
    }
    return 0;
}
