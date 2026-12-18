// 程序坞图块插件：在 Winc 退出后仍由程序坞进程加载，按偏好设置中的图标像素绘制程序坞图标。

#import <AppKit/AppKit.h>

static NSString *const kWincBundleID = @"com.deeix.winc";
static NSString *const kWincDockIconKey = @"WincDockIcon";
static NSString *const kWincIconDidChangeNotification = @"com.deeix.winc.iconDidChange";

@interface WincDockTilePlugin : NSObject <NSDockTilePlugIn>
@property (nonatomic, strong, nullable) NSDockTile *dockTile;
@property (nonatomic, strong, nullable) id observer;
@end

@implementation WincDockTilePlugin

- (void)setDockTile:(nullable NSDockTile *)dockTile {
    if (self.observer != nil) {
        [[NSDistributedNotificationCenter defaultCenter] removeObserver:self.observer];
        self.observer = nil;
    }
    _dockTile = dockTile;
    if (dockTile == nil) {
        return;
    }

    [self applyIconToTile:dockTile];

    __weak typeof(self) weakSelf = self;
    self.observer = [[NSDistributedNotificationCenter defaultCenter]
        addObserverForName:kWincIconDidChangeNotification
                    object:nil
                     queue:[NSOperationQueue mainQueue]
                usingBlock:^(NSNotification * _Nonnull note) {
                    (void)note;
                    WincDockTilePlugin *strongSelf = weakSelf;
                    if (strongSelf != nil && strongSelf.dockTile != nil) {
                        [strongSelf applyIconToTile:strongSelf.dockTile];
                    }
                }];
}

- (void)applyIconToTile:(NSDockTile *)dockTile {
    NSUserDefaults *defaults = [[NSUserDefaults alloc] initWithSuiteName:kWincBundleID];
    NSData *data = [defaults dataForKey:kWincDockIconKey];
    NSImage *image = (data != nil) ? [[NSImage alloc] initWithData:data] : nil;

    dispatch_async(dispatch_get_main_queue(), ^{
        if (image == nil) {
            dockTile.contentView = nil;
        } else {
            NSImageView *view = [[NSImageView alloc]
                initWithFrame:NSMakeRect(0, 0, dockTile.size.width, dockTile.size.height)];
            view.wantsLayer = YES;
            view.image = image;
            dockTile.contentView = view;
        }
        [dockTile display];
    });
}

@end
