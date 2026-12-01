// Source and recipient run as separate processes. Only this fixture's file URL is accepted.
#import <AppKit/AppKit.h>
#import <unistd.h>

static NSString *marker(NSString *name) {
    NSString *directory = NSProcessInfo.processInfo.arguments[0].stringByDeletingLastPathComponent;
    return [directory stringByAppendingPathComponent:name];
}
static void record(NSString *name, NSString *value) {
    if (![value writeToFile:marker(name) atomically:YES encoding:NSUTF8StringEncoding error:NULL]) _exit(2);
}
@interface FileSource : NSView <NSDraggingSource>
@end
@implementation FileSource
- (void)mouseDown:(NSEvent *)event { /* Let AppKit deliver mouseDragged: to this source. */ }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)mouseDragged:(NSEvent *)event {
    NSURL *file = [NSURL fileURLWithPath:marker(@"payload.txt")];
    NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:file];
    NSPoint at = [self convertPoint:event.locationInWindow fromView:nil];
    NSImage *image = [NSImage imageWithSystemSymbolName:@"doc" accessibilityDescription:nil];
    [item setDraggingFrame:NSMakeRect(at.x, at.y, 20, 20) contents:image];
    [self beginDraggingSessionWithItems:@[item] event:event source:self];
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return NSDragOperationCopy;
}
- (void)draggingSession:(NSDraggingSession *)session willBeginAtPoint:(NSPoint)point {
    record(@"started", @"yes");
}
- (void)draggingSession:(NSDraggingSession *)session endedAtPoint:(NSPoint)point operation:(NSDragOperation)operation {
    record(@"ended", [@(operation) stringValue]);
}
@end
@interface FileReceiver : NSView <NSDraggingDestination>
@property NSUInteger deliveries;
@end
@implementation FileReceiver
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    record(@"over", [@(self.window.windowNumber) stringValue]);
    return [NSProcessInfo.processInfo.arguments containsObject:@"--reject"] ? NSDragOperationNone : NSDragOperationCopy;
}
- (void)draggingExited:(id<NSDraggingInfo>)sender { record(@"over", @"none"); }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    NSArray<NSURL *> *urls = [sender.draggingPasteboard readObjectsForClasses:@[NSURL.class]
        options:@{NSPasteboardURLReadingFileURLsOnlyKey:@YES}];
    NSURL *expected = [NSURL fileURLWithPath:marker(@"payload.txt")].URLByResolvingSymlinksInPath;
    if (urls.count != 1 || ![urls.firstObject.URLByResolvingSymlinksInPath isEqual:expected]) return NO;
    self.deliveries++;
    record(@"receipt", [NSString stringWithFormat:@"%ld %lu", (long)self.window.windowNumber, (unsigned long)self.deliveries]);
    return YES;
}
@end

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc < 2) return 2;
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app finishLaunching];
        BOOL source = [NSProcessInfo.processInfo.arguments[1] isEqualToString:@"source"];
        BOOL pair = [NSProcessInfo.processInfo.arguments[1] isEqualToString:@"target"];
        BOOL cover = [NSProcessInfo.processInfo.arguments[1] isEqualToString:@"cover"];
        BOOL second = [NSProcessInfo.processInfo.arguments containsObject:@"--secondary"];
        NSArray<NSScreen *> *screens = NSScreen.screens;
        if (screens.count < (second ? 2 : 1)) return 3;
        NSRect area = screens[second ? 1 : 0].visibleFrame;
        NSRect frame = NSMakeRect(NSMidX(area) + (source ? -250 : -63), NSMidY(area) - 85,
                                  source ? 160 : 300, 170);
        __attribute__((objc_precise_lifetime)) NSMutableArray *windows = [NSMutableArray array];
        for (NSUInteger i = 0; i < (pair ? 2 : 1); i++) {
            NSWindow *window = [[NSWindow alloc] initWithContentRect:frame
                styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable
                backing:NSBackingStoreBuffered defer:NO];
            window.releasedWhenClosed = NO;
            window.tabbingMode = NSWindowTabbingModeDisallowed;
            window.level = NSFloatingWindowLevel;
            window.title = source ? @"Drag source" : (i || cover ? @"Cover" : @"File recipient");
            window.contentView = source ? [FileSource new] : [FileReceiver new];
            if (!source) [window.contentView registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
            [window setFrame:[window frameRectForContentRect:frame] display:YES];
            [window orderFrontRegardless];
            [windows addObject:window];
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            for (NSWindow *w in windows) printf("%ld ", (long)w.windowNumber);
            puts(""); fflush(stdout);
        });
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 30 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ _exit(4); });
        [app run];
    }
}
