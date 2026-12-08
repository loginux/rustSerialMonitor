//! 把一组串口事件格式化成一条通知，避免多条通知互相覆盖。

use crate::ports::PortEvent;

pub struct Notification {
    pub title: String,
    pub body: String,
}

/// 没有事件时返回 `None`。多个事件合并成一条通知。
pub fn format_events(events: &[PortEvent]) -> Option<Notification> {
    if events.is_empty() {
        return None;
    }

    let mut inserted = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();

    for event in events {
        match event {
            PortEvent::Inserted(port) => inserted.push(port),
            PortEvent::Removed(port) => removed.push(port),
            PortEvent::DescriptionChanged { name, old, new } => {
                changed.push((name, old, new));
            }
        }
    }

    let mut lines = Vec::new();
    for port in &inserted {
        lines.push(format!("新串口 {} 已插入", port.display()));
    }
    for port in &removed {
        lines.push(format!("串口 {} 已移除", port.display()));
    }
    for (name, old, new) in &changed {
        let old = if old.is_empty() {
            "(无描述)"
        } else {
            old.as_str()
        };
        let new = if new.is_empty() {
            "(无描述)"
        } else {
            new.as_str()
        };
        lines.push(format!("串口 {name} 描述已变更: {old} -> {new}"));
    }

    let title = match (inserted.is_empty(), removed.is_empty(), changed.is_empty()) {
        (false, true, true) => "串口已连接",
        (true, false, true) => "串口已断开",
        (true, true, false) => "串口信息已更新",
        _ => "串口已变更",
    };

    Some(Notification {
        title: title.into(),
        body: lines.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::Port;

    fn port(name: &str, desc: &str) -> Port {
        Port {
            name: name.into(),
            description: desc.into(),
        }
    }

    #[test]
    fn empty_events_produce_nothing() {
        assert!(format_events(&[]).is_none());
    }

    #[test]
    fn inserted_only() {
        let n = format_events(&[PortEvent::Inserted(port("COM3", "CH340"))]).unwrap();
        assert_eq!(n.title, "串口已连接");
        assert!(n.body.contains("COM3:CH340"));
        assert!(n.body.contains("已插入"));
    }

    #[test]
    fn removed_only() {
        let n = format_events(&[PortEvent::Removed(port("COM3", "CH340"))]).unwrap();
        assert_eq!(n.title, "串口已断开");
        assert!(n.body.contains("已移除"));
    }

    #[test]
    fn mixed_insert_and_remove() {
        let n = format_events(&[
            PortEvent::Inserted(port("COM3", "CH340")),
            PortEvent::Removed(port("COM4", "CP210x")),
        ])
        .unwrap();
        assert_eq!(n.title, "串口已变更");
        assert_eq!(n.body.lines().count(), 2);
    }

    #[test]
    fn description_changed() {
        let n = format_events(&[PortEvent::DescriptionChanged {
            name: "COM3".into(),
            old: "A".into(),
            new: "B".into(),
        }])
        .unwrap();
        assert_eq!(n.title, "串口信息已更新");
        assert!(n.body.contains("A -> B"));
    }
}
