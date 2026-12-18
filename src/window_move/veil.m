// Main-thread presentation only. Capture callbacks never show a window, post
// input or keep the transfer alive. The Rust Slide owns the sole strong handle.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

#import <dlfcn.h>
// An AppKit "stationary" panel still slides with the desktop on 27.3.
// Use a short-lived application space only for our own non-activating panel.
// Verify the resulting membership, not the return register of private calls.
typedef struct {
    int (*connection)(void);
    int (*create)(int, int, int);
    int (*type)(int, uint64_t);
    void (*level)(int, int, int);
    void (*show)(int, CFArrayRef);
    void (*attach)(int, int, CFArrayRef, int);
    CFArrayRef (*spaces)(int, int, CFArrayRef);
    void (*destroy)(int, uint64_t);
} AMPanelAPI;
static AMPanelAPI api;
static bool loadPanelAPI(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        api.connection = dlsym(RTLD_DEFAULT, "SLSMainConnectionID");
        api.create = dlsym(RTLD_DEFAULT, "SLSSpaceCreate");
        api.type = dlsym(RTLD_DEFAULT, "SLSSpaceGetType");
        api.level = dlsym(RTLD_DEFAULT, "SLSSpaceSetAbsoluteLevel");
        api.show = dlsym(RTLD_DEFAULT, "SLSShowSpaces");
        api.attach = dlsym(RTLD_DEFAULT, "SLSSpaceAddWindowsAndRemoveFromSpaces");
        api.spaces = dlsym(RTLD_DEFAULT, "SLSCopySpacesForWindows");
        api.destroy = dlsym(RTLD_DEFAULT, "SLSSpaceDestroy");
    });
    return api.connection && api.create && api.type && api.level && api.show && api.attach &&
           api.spaces && api.destroy;
}

@interface AMTransferPanel : NSPanel
@end
@implementation AMTransferPanel
- (BOOL)canBecomeKeyWindow {
    return NO;
}
- (BOOL)canBecomeMainWindow {
    return NO;
}
@end

@interface AMTransferVeil : NSObject
@property CGDirectDisplayID display;
@property NSRect frame;
@property(strong) NSImage *image;
@property(strong) NSPanel *panel;
@property int connection;
@property int layerID;
@property BOOL failed;
@property BOOL hiddenCursor;
@property BOOL didCover;
@end

@implementation AMTransferVeil
- (void)restoreCursor {
    if (_hiddenCursor) {
        CGDisplayShowCursor(_display);
        _hiddenCursor = NO;
    }
}
- (void)remove {
    [self restoreCursor];
    _panel.alphaValue = 0;
    [_panel orderOut:nil];
    _panel.contentView = nil;
    _panel = nil;
    if (_layerID > 0) {
        api.destroy(_connection, _layerID);
        _layerID = 0;
    }
    _image = nil;
    _failed = YES;
}

- (void)dealloc {
    [self remove];
}

- (void)capture:(SCShareableContent *)content
            pid:(pid_t)pid
         window:(CGWindowID)window API_AVAILABLE(macos(14.2)) {
    SCDisplay *display = nil;
    for (SCDisplay *item in content.displays) {
        if (item.displayID == _display)
            display = item;
    }
    NSMutableArray *excluded = [NSMutableArray array];
    BOOL found = NO;
    for (SCWindow *item in content.windows) {
        if (item.windowID == window && item.owningApplication.processID == pid && item.onScreen) {
            found = YES;
            [excluded addObject:item];
        } else if (item.owningApplication.processID == getpid() &&
                   item.windowLayer > kCGNormalWindowLevel) {
            // Omit our focus border, but preserve the low-level privacy background.
            [excluded addObject:item];
        }
    }
    if (!found || !display) {
        _failed = YES;
        return;
    }
    SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display
                                                      excludingWindows:excluded];
    filter.includeMenuBar = YES;
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    config.showsCursor = NO;
    config.width = lround(NSWidth(_frame) * filter.pointPixelScale);
    config.height = lround(NSHeight(_frame) * filter.pointPixelScale);
    __weak AMTransferVeil *weak = self;
    [SCScreenshotManager
        captureImageWithFilter:filter
                 configuration:config
             completionHandler:^(CGImageRef image, NSError *error) {
                 CGImageRef result = (error || !image) ? NULL : CGImageRetain(image);
                 dispatch_async(dispatch_get_main_queue(), ^{
                     AMTransferVeil *owner = weak;
                     if (owner && !owner.failed && result && CGImageGetWidth(result) == config.width &&
                         CGImageGetHeight(result) == config.height) {
                         owner.image = [[NSImage alloc] initWithCGImage:result size:owner.frame.size];
                     } else {
                         owner.failed = YES;
                     }
                     if (result)
                         CGImageRelease(result);
                 });
             }];
}
@end

void *am_veil_begin(CGDirectDisplayID display, pid_t pid, CGWindowID window) {
    if (@available(macOS 14.2, *)) {
        if (!loadPanelAPI() || !CGPreflightScreenCaptureAccess())
            return NULL;
        NSScreen *screen = nil;
        for (NSScreen *item in NSScreen.screens) {
            if ([item.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == display)
                screen = item;
        }
        if (!screen || !SCScreenshotManager.class)
            return NULL;
        AMTransferVeil *veil = [AMTransferVeil new];
        veil.display = display;
        veil.frame = screen.frame;
        __weak AMTransferVeil *weak = veil;
        [SCShareableContent
            getShareableContentExcludingDesktopWindows:NO
                                   onScreenWindowsOnly:YES
                                     completionHandler:^(SCShareableContent *content, NSError *error) {
                                         dispatch_async(dispatch_get_main_queue(), ^{
                                             AMTransferVeil *owner = weak;
                                             if (!owner || owner.failed)
                                                 return;
                                             if (!content || error)
                                                 owner.failed = YES;
                                             else
                                                 [owner capture:content pid:pid window:window];
                                         });
                                     }];
        return (__bridge_retained void *)veil;
    }
    return NULL;
}

// -1 unavailable, 0 still waiting, 1 ready. Only called on the main thread.
int am_veil_status(void *handle) {
    AMTransferVeil *veil = (__bridge AMTransferVeil *)handle;
    return veil.failed ? -1 : (veil.image ? 1 : 0);
}

void am_veil_show_cursor(void *handle) { [(__bridge AMTransferVeil *)handle restoreCursor]; }

void am_veil_hide_cursor(void *handle) {
    AMTransferVeil *veil = (__bridge AMTransferVeil *)handle;
    if (!veil.hiddenCursor) {
        CGError e = CGDisplayHideCursor(veil.display);

        veil.hiddenCursor = e == kCGErrorSuccess;
    }
}

static void fade(NSPanel *panel, CGFloat alpha, void (^done)(void)) {
    [NSAnimationContext
        runAnimationGroup:^(NSAnimationContext *context) {
            context.duration = NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion
                                   ? 0
                                   : (alpha > 0 ? 0.080 : 0.120);
            context.timingFunction =
                [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseInEaseOut];
            panel.animator.alphaValue = alpha;
        }
        completionHandler:done];
}

bool am_veil_show(void *handle) {
    AMTransferVeil *veil = (__bridge AMTransferVeil *)handle;
    if (!veil.image || veil.failed || !CGPreflightScreenCaptureAccess())
        return false;
    NSPanel *panel = [[AMTransferPanel alloc]
        initWithContentRect:veil.frame
                  styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                    backing:NSBackingStoreBuffered
                      defer:NO];
    panel.releasedWhenClosed = NO;
    panel.hidesOnDeactivate = NO;
    panel.ignoresMouseEvents = YES;
    // Never reveal the default window background while being attached to
    // the application layer. Let other apps keep drawing beneath the image.
    panel.opaque = NO;
    panel.backgroundColor = NSColor.clearColor;
    panel.hasShadow = NO;
    panel.animationBehavior = NSWindowAnimationBehaviorNone;
    panel.collectionBehavior =
        NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle;
    panel.level = NSScreenSaverWindowLevel;
    panel.accessibilityElement = NO;
    [panel setFrame:veil.frame display:NO];
    NSImageView *view = [NSImageView imageViewWithImage:veil.image];
    view.imageScaling = NSImageScaleAxesIndependently;
    view.frame = (NSRect){NSZeroPoint, veil.frame.size};
    view.wantsLayer = YES;
    panel.contentView = view;
    panel.alphaValue = 0;
    veil.panel = panel;
    [view layoutSubtreeIfNeeded];
    [view displayIfNeeded];
    [panel orderFrontRegardless];
    [panel display];
    return panel.visible;
}

bool am_veil_pin(void *handle) {
    AMTransferVeil *veil = (__bridge AMTransferVeil *)handle;
    NSPanel *panel = veil.panel;
    if (!panel.visible || panel.windowNumber <= 0 || veil.layerID)
        return false;
    int c = api.connection();
    if (!c)
        return false;
    int layer = api.create(c, 1, 0);
    if (layer <= 0)
        return false;
    veil.layerID = layer;
    veil.connection = c;
    if (api.type(c, layer) != 3)
        return false;
    api.level(c, layer, (int)NSPopUpMenuWindowLevel);
    NSArray *ids = @[ @(panel.windowNumber) ];
    api.show(c, (__bridge CFArrayRef) @[ @(layer) ]);
    api.attach(c, layer, (__bridge CFArrayRef)ids, 7);
    NSArray *membership = CFBridgingRelease(api.spaces(c, 0xffff, (__bridge CFArrayRef)ids));

    if (![membership isKindOfClass:NSArray.class] || ![membership isEqualToArray:@[ @(layer) ]])
        return false;
    // If the normal transfer callback is delayed, never leave a stale
    // desktop over other apps. Cancellation and sleep remove it immediately.
    __weak AMTransferVeil *weak = veil;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        [weak remove];
    });
    fade(panel, 1, ^{
        weak.didCover = YES;
    });
    return true;
}

bool am_veil_opaque(void *handle) {
    AMTransferVeil *veil = (__bridge AMTransferVeil *)handle;
    return veil.didCover && veil.panel.visible && veil.panel.alphaValue >= 0.999;
}

void am_veil_finish(void *handle, bool success) {
    AMTransferVeil *veil = (__bridge_transfer AMTransferVeil *)handle;
    if (success && veil.panel.visible) {
        [veil restoreCursor];
        fade(veil.panel, 0, ^{
            [veil remove];
        });
        __weak AMTransferVeil *weak = veil;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 425 * NSEC_PER_MSEC), dispatch_get_main_queue(),
                       ^{
                           [weak remove];
                       });
    } else {
        [veil remove];
    }
}
