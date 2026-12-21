//! Cancellation and disconnection of remote sessions.

use super::*;

impl App {
    /// 取消正在进行的连接（提示上的「取消」）：结束 `ssh`，后台的连接随即以失败返回；服务
    /// 进程已经启动、正在取得目录的路径时同样有效。
    pub(in crate::app) fn cancel_remote(&mut self) {
        if let Some(abort) = &self.remote.abort {
            self.remote.declined = true;
            abort.abort();
        }
    }

    /// 命令「断开 SSH 连接」：关闭打开的远端目录，并断开到该主机的连接。
    ///
    /// 连接是进程内各窗口共用的：其他窗口打开着同一主机上的目录时，它们会提示连接已断开。
    pub(in crate::app) fn remote_disconnect(&mut self) {
        let target = (self.editor.root())
            .and_then(winc_backend::locate)
            .map(|location| location.target);
        let Some(target) = target else {
            return;
        };
        // 已提示过：关闭目录的过程中不再弹出连接中断的提示。
        self.remote.lost = true;
        self.close_folder();
        remote::disconnect(&target);
    }

    /// 关闭远程模块时调用：断开全部连接。
    pub(in crate::app) fn stop_remote(&mut self) {
        remote::disconnect_all();
    }
}
