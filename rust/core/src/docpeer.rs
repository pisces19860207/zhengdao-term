// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! T14 文档桥：`SO_PEERCRED` 对端 UID 查询薄封装。
//! 仅被 `docbridge` 的 UDS 服务端用于确认连接来自本 App 同一 UID 的 guest 进程。

#[cfg(unix)]
pub fn peer_uid(stream: &std::os::unix::net::UnixStream) -> std::io::Result<u32> {
    use std::os::fd::AsRawFd;

    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: stream 的 fd 在调用期间有效；cred/len 都是本栈上的有效可写内存，len 初值为 ucred 实际大小；
    // 仅查询本地 SOCK_STREAM Unix socket 的 SO_PEERCRED，失败返回错误码不读取未初始化内存。
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut libc::ucred as *mut libc::c_void,
            &mut len,
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if len as usize != std::mem::size_of::<libc::ucred>() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "SO_PEERCRED 返回长度异常",
        ));
    }
    Ok(cred.uid)
}

#[cfg(not(unix))]
pub fn peer_uid(_stream: &()) -> std::io::Result<u32> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "当前平台不支持 SO_PEERCRED",
    ))
}