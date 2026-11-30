// Disposable app for check-scene-launch.sh. Never activates or opens documents.
#import <AppKit/AppKit.h>
#import <unistd.h>

@interface SceneFixtureDelegate : NSObject <NSApplicationDelegate>
@property(copy) void (^reopen)(void);
- (void)openWindow:(id)sender;
@end

@implementation SceneFixtureDelegate
- (BOOL)applicationShouldHandleReopen:(NSApplication *)app hasVisibleWindows:(BOOL)visible {
    return NO;
}
- (void)openWindow:(id)sender {
    if (self.reopen) self.reopen();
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
            if (windows.count >= 3 && windows.count < 8) createWindow(windows.count);
        };
        app.delegate = delegate;
        NSMenu *main = [[NSMenu alloc] initWithTitle:@""];
        NSMenuItem *applicationMenu = [[NSMenuItem alloc] initWithTitle:@""
                                                               action:NULL keyEquivalent:@""];
        applicationMenu.submenu = [[NSMenu alloc] initWithTitle:@""];
        [main addItem:applicationMenu];
        NSMenuItem *file = [[NSMenuItem alloc] initWithTitle:@"File" action:NULL keyEquivalent:@""];
        NSMenu *fileMenu = [[NSMenu alloc] initWithTitle:@"File"];
        NSMenuItem *newWindow = [fileMenu addItemWithTitle:@"New Window"
                                                  action:@selector(openWindow:) keyEquivalent:@"n"];
        newWindow.target = delegate;
        [main addItem:file];
        file.submenu = fileMenu;
        app.mainMenu = main;
        for (NSUInteger i = 0; i < 3; i++) {
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)i * NSEC_PER_SEC),
                           dispatch_get_main_queue(), ^{ createWindow(i); });
        }
        NSURL *directory = NSBundle.mainBundle.bundleURL.URLByDeletingLastPathComponent;
        NSURL *hideRequest = [directory URLByAppendingPathComponent:@"hide"];
        NSURL *minimizeRequest = [directory URLByAppendingPathComponent:@"minimize"];
        NSURL *renameRequest = [directory URLByAppendingPathComponent:@"rename"];
        [NSTimer scheduledTimerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *timer) {
            NSFileManager *files = NSFileManager.defaultManager;
            if ([files removeItemAtURL:hideRequest error:NULL]) [app hide:nil];
            if ([files removeItemAtURL:minimizeRequest error:NULL]) {
                [windows.lastObject miniaturize:nil];
            }
            if ([files removeItemAtURL:renameRequest error:NULL]) {
                for (NSUInteger i = 0; i < windows.count; i++) {
                    windows[i].title = [NSString stringWithFormat:@"Renamed %lu", (unsigned long)i];
                }
            }
        }];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 45 * NSEC_PER_SEC),
                       dispatch_get_main_queue(), ^{ [app terminate:nil]; });
        [app run];
    }
    return 0;
}
