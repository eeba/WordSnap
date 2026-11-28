//! SM-2 间隔重复算法（独立封装，纯函数，含单元测试）。
//! 复习质量：0 = 不认识，1 = 模糊，2 = 认识。
//! 单位统一为分钟，由调度器换算到期时间。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CardState {
    /// 连续答对次数（认识/模糊累加，不认识清零）
    pub reps: u32,
    /// 历史错误次数
    pub lapses: u32,
    /// 易度因子 1.3 ~ 3.0
    pub ease: f64,
    /// 当前间隔（分钟）
    pub interval_min: f64,
}

impl CardState {
    /// 新收录单词：10 分钟后首次复习
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new_word() -> Self {
        CardState { reps: 0, lapses: 0, ease: 2.5, interval_min: 10.0 }
    }

    /// 依据上次状态与本次评分计算新状态。
    pub fn review(&self, q: u8) -> CardState {
        let mut s = *self;
        match q {
            0 => {
                // 不认识：回到 5 分钟，降低易度，清零连续
                s.reps = 0;
                s.lapses += 1;
                s.ease = (s.ease - 0.25).max(1.3);
                s.interval_min = 5.0;
            }
            1 => {
                // 模糊：留在短间隔重学（10~20 分钟），易度轻微下调
                s.reps = s.reps.saturating_sub(1);
                s.ease = (s.ease - 0.10).max(1.3);
                s.interval_min = if s.reps == 0 {
                    10.0
                } else {
                    s.interval_min.max(10.0).min(20.0)
                };
            }
            _ => {
                // 认识：按连续次数阶梯推进
                s.reps += 1;
                s.ease = (s.ease + 0.05).min(3.0);
                s.interval_min = match s.reps {
                    1 => 1440.0,  // 1 天
                    2 => 4320.0,  // 3 天
                    3 => 10080.0, // 7 天
                    4 => 21600.0, // 15 天
                    _ => {
                        // 30 天起按易度放大历史间隔
                        (s.interval_min * s.ease).max(43200.0)
                    }
                };
            }
        }
        // 错误较多时压低间隔，避免“虚假掌握”
        if s.lapses >= 3 && q == 2 {
            s.interval_min = s.interval_min.min(10080.0);
        }
        s
    }

    /// 复习后状态是否达到“已掌握”（连续 5 次认识且间隔 >= 30 天）
    pub fn is_mastered(&self) -> bool {
        self.reps >= 5 && self.interval_min >= 43200.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_word_first_review_10min() {
        let s = CardState::new_word();
        assert_eq!(s.interval_min, 10.0);
    }

    #[test]
    fn ladder_of_success() {
        let mut s = CardState::new_word();
        s = s.review(2);
        assert_eq!(s.interval_min, 1440.0); // 1 天
        s = s.review(2);
        assert_eq!(s.interval_min, 4320.0); // 3 天
        s = s.review(2);
        assert_eq!(s.interval_min, 10080.0); // 7 天
        s = s.review(2);
        assert_eq!(s.interval_min, 21600.0); // 15 天
        s = s.review(2);
        assert!(s.interval_min >= 43200.0); // >= 30 天
        assert!(s.is_mastered());
    }

    #[test]
    fn again_resets_to_five_minutes() {
        let mut s = CardState::new_word();
        for _ in 0..4 {
            s = s.review(2);
        }
        let big = s.interval_min;
        s = s.review(0);
        assert_eq!(s.interval_min, 5.0);
        assert_eq!(s.reps, 0);
        assert!(s.ease < 2.5);
        assert!(s.interval_min < big);
    }

    #[test]
    fn fuzzy_keeps_short_interval() {
        let s = CardState::new_word();
        let s2 = s.review(1);
        assert_eq!(s2.interval_min, 10.0);
        let s3 = CardState { reps: 3, interval_min: 10080.0, ..s }.review(1);
        assert!((10.0..=20.0).contains(&s3.interval_min));
    }

    #[test]
    fn ease_bounds() {
        let mut s = CardState::new_word();
        for _ in 0..50 {
            s = s.review(2);
        }
        assert!(s.ease <= 3.0);
        for _ in 0..50 {
            s = s.review(0);
        }
        assert!(s.ease >= 1.3);
    }

    #[test]
    fn long_lapse_history_caps_interval() {
        let mut s = CardState { reps: 0, lapses: 5, ease: 2.5, interval_min: 5.0 };
        s = s.review(2);
        assert!(s.interval_min <= 10080.0); // 频繁出错的词不会一步跳到 30 天
    }

    #[test]
    fn intervals_monotonic_on_success() {
        let mut s = CardState::new_word();
        let mut prev = 0.0;
        for _ in 0..6 {
            s = s.review(2);
            assert!(s.interval_min > prev);
            prev = s.interval_min;
        }
    }
}
