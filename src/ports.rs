//! 纯逻辑：串口模型、扫描结果 diff、COM 口过滤与排序。
//!
//! 这个模块不依赖 Win32，方便单元测试。

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// 形如 `COM3`，作为唯一键。
    pub name: String,
    /// 设备描述，可能为空。
    pub description: String,
}

impl Port {
    /// 菜单/通知里显示的文本：`COM3:描述`，无描述时只显示 `COM3`。
    pub fn display(&self) -> String {
        if self.description.is_empty() {
            self.name.clone()
        } else {
            format!("{}:{}", self.name, self.description)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortEvent {
    Inserted(Port),
    Removed(Port),
    DescriptionChanged {
        name: String,
        old: String,
        new: String,
    },
}

pub type PortMap = BTreeMap<String, Port>;

/// 按 COM 口名比较新旧快照。描述变化单独报，不再误报成拔插。
pub fn diff(old: &PortMap, new: &PortMap) -> Vec<PortEvent> {
    let mut events = Vec::new();

    for (name, port) in new {
        match old.get(name) {
            None => events.push(PortEvent::Inserted(port.clone())),
            Some(previous) if previous.description != port.description => {
                events.push(PortEvent::DescriptionChanged {
                    name: name.clone(),
                    old: previous.description.clone(),
                    new: port.description.clone(),
                });
            }
            _ => {}
        }
    }

    for (name, port) in old {
        if !new.contains_key(name) {
            events.push(PortEvent::Removed(port.clone()));
        }
    }

    events
}

/// 校验并规范化 COM 口名：`COM` + 至少一位数字，大小写不敏感。
pub fn parse_com_port(raw: &str) -> Option<String> {
    let s = raw.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    let prefix = s.get(..3)?;
    if !prefix.eq_ignore_ascii_case("COM") {
        return None;
    }
    let digits = &s[3..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("COM{digits}"))
}

/// `COM10` → `10`，用于自然排序。
pub fn com_number(name: &str) -> Option<u32> {
    name.strip_prefix("COM")?.parse().ok()
}

/// 自然排序：COM1, COM2, COM10, COM11。
pub fn natural_sort(ports: &mut [Port]) {
    ports.sort_by_key(|port| {
        (
            com_number(&port.name).unwrap_or(u32::MAX),
            port.name.clone(),
        )
    });
}

/// 持有最近一次成功扫描的快照。
///
/// - 扫描失败时什么都不做（绝不把失败当成“全部移除”）；
/// - 首次成功扫描只建立基线，不发事件（避免启动扫描失败后误报一堆“插入”）。
#[derive(Default)]
pub struct PortTracker {
    current: Option<PortMap>,
}

impl PortTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_scan<E>(&mut self, scan: Result<PortMap, E>) -> Vec<PortEvent> {
        match scan {
            Ok(new_ports) => {
                let events = match &self.current {
                    Some(old) => diff(old, &new_ports),
                    None => Vec::new(),
                };
                self.current = Some(new_ports);
                events
            }
            Err(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, desc: &str) -> Port {
        Port {
            name: name.into(),
            description: desc.into(),
        }
    }

    fn map(ports: &[Port]) -> PortMap {
        ports.iter().cloned().map(|p| (p.name.clone(), p)).collect()
    }

    #[test]
    fn parse_valid_com_names() {
        assert_eq!(parse_com_port("COM3").as_deref(), Some("COM3"));
        assert_eq!(parse_com_port("com10").as_deref(), Some("COM10"));
        assert_eq!(parse_com_port("COM3\0").as_deref(), Some("COM3"));
        assert_eq!(parse_com_port(" COM1 ").as_deref(), Some("COM1"));
    }

    #[test]
    fn parse_rejects_invalid_names() {
        for raw in [
            "",
            "COM",
            "COMX",
            "LPT1",
            "COM3A",
            "COM-1",
            "COM 3",
            "COM3:desc",
        ] {
            assert_eq!(parse_com_port(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn display_handles_missing_description() {
        assert_eq!(port("COM3", "").display(), "COM3");
        assert_eq!(
            port("COM3", "USB-SERIAL CH340").display(),
            "COM3:USB-SERIAL CH340"
        );
    }

    #[test]
    fn diff_detects_insert_remove_and_change() {
        let old = map(&[port("COM1", "A"), port("COM2", "B")]);
        let new = map(&[port("COM1", "A2"), port("COM3", "C")]);
        let events = diff(&old, &new);

        assert!(events.contains(&PortEvent::Inserted(port("COM3", "C"))));
        assert!(events.contains(&PortEvent::Removed(port("COM2", "B"))));
        assert!(events.contains(&PortEvent::DescriptionChanged {
            name: "COM1".into(),
            old: "A".into(),
            new: "A2".into()
        }));
        assert_eq!(events.len(), 3);
    }

    #[test]
    fn diff_no_change_is_empty() {
        let a = map(&[port("COM1", "A")]);
        assert!(diff(&a, &a).is_empty());
    }

    /// V1.2.1 回归：空系统启动后插入第一个串口必须产生事件。
    #[test]
    fn first_insert_after_empty_baseline_is_reported() {
        let mut tracker = PortTracker::new();
        assert!(tracker.apply_scan::<()>(Ok(PortMap::new())).is_empty()); // 启动基线
        let events = tracker.apply_scan::<()>(Ok(map(&[port("COM1", "A")])));
        assert_eq!(events, vec![PortEvent::Inserted(port("COM1", "A"))]);
    }

    #[test]
    fn failed_scan_does_not_remove_ports() {
        let mut tracker = PortTracker::new();
        tracker.apply_scan::<()>(Ok(map(&[port("COM1", "A")])));

        let events = tracker.apply_scan(Err::<PortMap, _>("scan failed"));
        assert!(events.is_empty());

        // 失败后仍然记得 COM1，下一次成功扫描才报移除。
        let events = tracker.apply_scan::<()>(Ok(PortMap::new()));
        assert_eq!(events, vec![PortEvent::Removed(port("COM1", "A"))]);
    }

    #[test]
    fn initial_failed_scan_adopts_silently() {
        let mut tracker = PortTracker::new();
        assert!(tracker.apply_scan(Err::<PortMap, _>("boom")).is_empty());
        assert!(
            tracker
                .apply_scan::<()>(Ok(map(&[port("COM1", "A")])))
                .is_empty()
        );

        let events = tracker.apply_scan::<()>(Ok(map(&[port("COM1", "A"), port("COM2", "B")])));
        assert_eq!(events, vec![PortEvent::Inserted(port("COM2", "B"))]);
    }

    #[test]
    fn natural_sort_orders_com_numerically() {
        let mut list = vec![
            port("COM10", ""),
            port("COM2", ""),
            port("COM1", ""),
            port("COM11", ""),
        ];
        natural_sort(&mut list);
        let names: Vec<_> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["COM1", "COM2", "COM10", "COM11"]);
    }
}
