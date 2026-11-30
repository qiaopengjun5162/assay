//! 测试专用：每次调用都给出互不相同的临时目录。
//!
//! 名字里必须同时带**进程号、时间戳、进程内序号**。三样都留着不是保险起见，
//! 少一样都出过事：
//!
//! - 只带固定名字（`assay-split-test`）：`cargo mutants --jobs 4` 会并行起四个
//!   测试进程，四个进程同时 `remove_dir_all` 同一个目录，A 删掉 B 正在读的文件。
//!   实测四份并发跑，`split_writes_every_row_exactly_once` 报「分片总量与索引不符
//!   left: 0 right: 37」，`pack_is_reproducible_and_hashes_line_up` 报「tar 字节
//!   不一致」。
//! - 只带进程号：同一进程里两次调用会重名（`cargo test` 是线程并行的）。
//! - 只带时间戳：高并发下同一纳秒撞名（`proof.rs` 早期写法），且两次调用之间
//!   的区别不可见。
//!
//! 为什么这件事重要到要单独一个模块：`cargo-mutants` 把「测试失败」一律记成
//! **caught**。一条脏测试偶然红一次，就会让**任意**变异体看起来被杀死——包括
//! 那些根本没被它触达的。于是同一份代码在本地和 CI 上给出相反的结论
//! （PR #113：本地 22 条存活 / CI 30 条 / 第三次 28 条），人只能去逐个怀疑
//! 「是不是平台差异」。真相是判定被噪声污染了。
//!
//! 这个模块只在 `#[cfg(test)]` 下编译，不进产物。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

/// 一个独占的临时目录，离开作用域时删掉。
///
/// 用 `Deref<Target = Path>` 是为了让调用点和 `PathBuf` 一致：
/// `dir.join("x")`、`dir.to_str()`、`dir.display()` 都照常可用。
pub(crate) struct TmpDir(PathBuf);

impl TmpDir {
    /// `tag` 只影响可读性（出问题时能一眼看出是哪个测试留下的垃圾），
    /// 不承担唯一性——唯一性由进程号 + 时间戳 + 序号保证。
    pub(crate) fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("assay-{tag}-{}-{nanos}-{seq}", std::process::id()));
        std::fs::create_dir_all(&path)
            .unwrap_or_else(|e| panic!("建不出临时目录 {}: {e}", path.display()));
        Self(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// 交出目录所有权，调用方负责清理。
    ///
    /// `TmpFile` 要用：它得先造目录、再把文件放进目录，两者由同一个守卫管。
    fn into_path(self) -> PathBuf {
        let p = self.0.clone();
        std::mem::forget(self); // 别在 Drop 里把刚交出去的目录删掉
        p
    }
}

impl std::ops::Deref for TmpDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TmpDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        // 删不掉不算失败：临时目录残留由系统清理，测试结论不该因此变红。
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 一个独占的临时**文件**，指向父目录里名为 `name` 的那个文件。
///
/// 存在的理由：多数测试只需要一个可读的路径，不关心目录布局。让它 `Deref` 到
/// 文件路径，调用点就能保留 `&path` / `path.to_str()` 的写法，而生命周期仍然
/// 由这个守卫持有——否则守卫在函数返回时就把目录删了，调用方读到的是一个
/// 已经不存在的路径。
pub(crate) struct TmpFile {
    dir: PathBuf,
    file: PathBuf,
}

impl TmpFile {
    pub(crate) fn new(tag: &str, name: &str) -> Self {
        // 把这个守卫的所有权接过来，否则它出了这行就把目录删了。
        let dir = TmpDir::new(tag).into_path();
        let file = dir.join(name);
        Self { dir, file }
    }

    pub(crate) fn write(&self, body: &[u8]) {
        std::fs::write(&self.file, body)
            .unwrap_or_else(|e| panic!("写不出 {}: {e}", self.file.display()));
    }

    pub(crate) fn write_str(&self, body: &str) {
        self.write(body.as_bytes());
    }
}

impl std::ops::Deref for TmpFile {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.file
    }
}

impl AsRef<Path> for TmpFile {
    fn as_ref(&self) -> &Path {
        &self.file
    }
}

impl Drop for TmpFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 名字必须唯一——重复就是这条规则的全部意义。
    #[test]
    fn names_are_unique() {
        let a = TmpDir::new("uniq");
        let b = TmpDir::new("uniq");
        assert_ne!(a.path(), b.path(), "两次分配拿到了同一个目录");
        assert!(a.is_dir() && b.is_dir(), "目录应当已经建好");
    }

    #[test]
    fn dropping_removes_the_directory() {
        let path = {
            let d = TmpDir::new("drop");
            std::fs::write(d.join("x.json"), b"{}").unwrap();
            d.path().to_path_buf()
        };
        assert!(!path.exists(), "离开作用域后目录应当被删掉");
    }
}
