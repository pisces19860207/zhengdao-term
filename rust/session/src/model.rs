// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 纯 pane 模型：主 pane + 至多一个副 pane，焦点切换与上下分屏几何。
//!
//! 这里不碰任何 syscall / 线程，方便在任意宿主机上做表格式单测。
//! 几何口径：单 pane 占满整个视口；双 pane 上下均分（主 pane 在上、副 pane 在下），
//! 行数不足 2 行时上下各保底 1 行。尺寸变化由调用方再同步到真实 PTY（TIOCSWINSZ）。

pub type PaneId = u32;

/// 主 pane 的固定 ID（与 JNI / Kotlin 侧约定一致，永不复用）。
pub const MAIN_PANE_ID: PaneId = 1;

/// 单个会话最多两块 pane（主 + 至多一个分屏）。
pub const MAX_PANES: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneGeometry {
    pub pane_id: PaneId,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneSlot {
    pub id: PaneId,
    pub cols: u16,
    pub rows: u16,
    pub alive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    TooManyPanes,
    PaneNotFound(PaneId),
    CannotCloseMain,
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModelError::TooManyPanes => write!(f, "最多只能有两块 pane"),
            ModelError::PaneNotFound(id) => write!(f, "pane {id} 不存在"),
            ModelError::CannotCloseMain => write!(f, "主 pane 不能关闭"),
        }
    }
}

impl std::error::Error for ModelError {}

#[derive(Debug, Clone)]
pub struct SessionModel {
    panes: Vec<PaneSlot>,
    active: PaneId,
    next_id: PaneId,
    total_cols: u16,
    total_rows: u16,
}

impl SessionModel {
    pub fn new(cols: u16, rows: u16) -> Self {
        let total_cols = cols.max(1);
        let total_rows = rows.max(1);
        Self {
            panes: vec![PaneSlot {
                id: MAIN_PANE_ID,
                cols: total_cols,
                rows: total_rows,
                alive: true,
            }],
            active: MAIN_PANE_ID,
            next_id: MAIN_PANE_ID + 1,
            total_cols,
            total_rows,
        }
    }

    pub fn panes(&self) -> &[PaneSlot] {
        &self.panes
    }

    pub fn pane(&self, id: PaneId) -> Option<&PaneSlot> {
        self.panes.iter().find(|p| p.id == id)
    }

    pub fn pane_count(&self) -> usize {
        self.panes.len()
    }

    pub fn active(&self) -> PaneId {
        self.active
    }

    pub fn total_cols(&self) -> u16 {
        self.total_cols
    }

    pub fn total_rows(&self) -> u16 {
        self.total_rows
    }

    pub fn has_secondary(&self) -> bool {
        self.panes.iter().any(|p| p.id != MAIN_PANE_ID)
    }

    pub fn secondary_id(&self) -> Option<PaneId> {
        self.panes.iter().find(|p| p.id != MAIN_PANE_ID).map(|p| p.id)
    }

    pub fn focus(&mut self, id: PaneId) -> bool {
        if self.panes.iter().any(|p| p.id == id && p.alive) {
            self.active = id;
            true
        } else {
            false
        }
    }

    /// 新建副 pane（最多两块），新 pane 成为焦点。返回新 pane 的 ID。
    pub fn split(&mut self) -> Result<PaneId, ModelError> {
        if self.panes.len() >= MAX_PANES {
            return Err(ModelError::TooManyPanes);
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.panes.push(PaneSlot {
            id,
            cols: self.total_cols,
            rows: self.total_rows,
            alive: true,
        });
        self.active = id;
        self.recompute_geometry();
        Ok(id)
    }

    /// 关闭副 pane；主 pane 不可关闭。返回本轮几何变化。
    pub fn close(&mut self, id: PaneId) -> Result<Vec<PaneGeometry>, ModelError> {
        if id == MAIN_PANE_ID {
            return Err(ModelError::CannotCloseMain);
        }
        let before = self.panes.len();
        self.panes.retain(|p| p.id != id);
        if self.panes.len() == before {
            return Err(ModelError::PaneNotFound(id));
        }
        self.active = MAIN_PANE_ID;
        Ok(self.recompute_geometry())
    }

    /// 更新总尺寸并返回所有 pane 的新几何。
    pub fn resize(&mut self, cols: u16, rows: u16) -> Vec<PaneGeometry> {
        self.total_cols = cols.max(1);
        self.total_rows = rows.max(1);
        self.recompute_geometry()
    }

    /// 标记某个 pane 的进程已退出（保留槽位信息；是否移除由宿主决定）。
    pub fn mark_exited(&mut self, id: PaneId) -> bool {
        if let Some(slot) = self.panes.iter_mut().find(|p| p.id == id) {
            slot.alive = false;
            true
        } else {
            false
        }
    }

    pub fn mark_alive(&mut self, id: PaneId) -> bool {
        if let Some(slot) = self.panes.iter_mut().find(|p| p.id == id) {
            slot.alive = true;
            true
        } else {
            false
        }
    }

    pub fn geometry(&self) -> Vec<PaneGeometry> {
        self.panes
            .iter()
            .map(|p| PaneGeometry {
                pane_id: p.id,
                cols: p.cols,
                rows: p.rows,
            })
            .collect()
    }

    fn recompute_geometry(&mut self) -> Vec<PaneGeometry> {
        let cols = self.total_cols.max(1);
        let count = self.panes.len();
        if count <= 1 {
            if let Some(main) = self.panes.first_mut() {
                main.cols = cols;
                main.rows = self.total_rows.max(1);
            }
            return self.geometry();
        }

        // 上下分屏：总行数至少按 2 行切，避免任一 pane 变成 0 行。
        let usable = self.total_rows.max(2);
        let top_rows = (usable / 2).max(1);
        let bottom_rows = (usable - top_rows).max(1);
        for (i, pane) in self.panes.iter_mut().enumerate() {
            pane.cols = cols;
            pane.rows = if i == 0 { top_rows } else { bottom_rows };
        }
        self.geometry()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_pane_fills_viewport_and_has_no_secondary() {
        let m = SessionModel::new(80, 24);
        assert_eq!(m.pane_count(), 1);
        assert_eq!(m.active(), MAIN_PANE_ID);
        assert!(!m.has_secondary());
        assert_eq!(
            m.geometry(),
            vec![PaneGeometry {
                pane_id: MAIN_PANE_ID,
                cols: 80,
                rows: 24
            }]
        );
    }

    #[test]
    fn split_adds_one_secondary_and_focuses_it() {
        let mut m = SessionModel::new(80, 24);
        let id = m.split().unwrap();
        assert_eq!(id, 2);
        assert_eq!(m.pane_count(), 2);
        assert!(m.has_secondary());
        assert_eq!(m.secondary_id(), Some(2));
        assert_eq!(m.active(), 2);
        // 24 行上下均分：12 + 12。
        assert_eq!(
            m.geometry(),
            vec![
                PaneGeometry {
                    pane_id: 1,
                    cols: 80,
                    rows: 12
                },
                PaneGeometry {
                    pane_id: 2,
                    cols: 80,
                    rows: 12
                },
            ]
        );
    }

    #[test]
    fn split_is_limited_to_two_panes() {
        let mut m = SessionModel::new(80, 24);
        assert!(m.split().is_ok());
        assert_eq!(m.split(), Err(ModelError::TooManyPanes));
        assert_eq!(m.pane_count(), 2);
    }

    #[test]
    fn odd_rows_give_extra_row_to_bottom_and_min_two_rows_survive() {
        let mut m = SessionModel::new(80, 25);
        m.split().unwrap();
        assert_eq!(m.pane(1).unwrap().rows, 12);
        assert_eq!(m.pane(2).unwrap().rows, 13);

        m.resize(80, 1);
        assert_eq!(m.pane(1).unwrap().rows, 1);
        assert_eq!(m.pane(2).unwrap().rows, 1);
    }

    #[test]
    fn resize_returns_new_geometry_for_all_panes() {
        let mut m = SessionModel::new(80, 24);
        m.split().unwrap();
        let g = m.resize(100, 30);
        assert_eq!(g[0], PaneGeometry { pane_id: 1, cols: 100, rows: 15 });
        assert_eq!(g[1], PaneGeometry { pane_id: 2, cols: 100, rows: 15 });
        assert_eq!(m.total_cols(), 100);
        assert_eq!(m.total_rows(), 30);
    }

    #[test]
    fn close_secondary_restores_primary_focus_and_full_height() {
        let mut m = SessionModel::new(80, 24);
        let id = m.split().unwrap();
        let g = m.close(id).unwrap();
        assert_eq!(g, vec![PaneGeometry { pane_id: 1, cols: 80, rows: 24 }]);
        assert_eq!(m.active(), MAIN_PANE_ID);
        assert_eq!(m.pane_count(), 1);
        assert!(!m.has_secondary());
    }

    #[test]
    fn close_main_or_missing_pane_is_rejected() {
        let mut m = SessionModel::new(80, 24);
        assert_eq!(m.close(MAIN_PANE_ID), Err(ModelError::CannotCloseMain));
        assert_eq!(m.close(99), Err(ModelError::PaneNotFound(99)));
        assert_eq!(m.pane_count(), 1);
    }

    #[test]
    fn focus_rejects_missing_or_dead_pane() {
        let mut m = SessionModel::new(80, 24);
        let id = m.split().unwrap();
        assert!(m.focus(1));
        assert_eq!(m.active(), 1);
        assert!(!m.focus(99));
        assert!(m.mark_exited(id));
        assert!(!m.focus(id));
        assert_eq!(m.active(), 1);
    }

    #[test]
    fn next_pane_id_is_not_reused_after_close() {
        let mut m = SessionModel::new(80, 24);
        let a = m.split().unwrap();
        m.close(a).unwrap();
        let b = m.split().unwrap();
        assert_ne!(a, b);
        assert_eq!(b, 3);
    }
}