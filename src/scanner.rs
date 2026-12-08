//! Win32 串口枚举：SetupDi 设备接口 + SERIALCOMM 注册表兜底。

use std::collections::BTreeMap;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DICS_FLAG_GLOBAL, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, DIREG_DEV, SETUP_DI_REGISTRY_PROPERTY,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SPDRP_DEVICEDESC,
    SPDRP_FRIENDLYNAME, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDeviceRegistryPropertyW,
    SetupDiOpenDevRegKey,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegEnumValueW,
    RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{GUID, PWSTR, w};

use crate::ports::{Port, PortMap, parse_com_port};

/// `GUID_DEVINTERFACE_COMPORT`（86E0D1E0-8089-11D0-9CE4-08003E301F73，见 ntddser.h）。
pub const GUID_DEVINTERFACE_COMPORT: GUID = GUID::from_u128(0x86E0D1E0_8089_11D0_9CE4_08003E301F73);

#[derive(Debug)]
pub struct ScanError(pub String);

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ScanError {}

/// 扫描当前所有串口。单个设备失败只跳过该设备，不影响整体结果。
pub fn scan_ports() -> Result<PortMap, ScanError> {
    unsafe { scan_ports_inner() }
}

unsafe fn scan_ports_inner() -> Result<PortMap, ScanError> {
    let mut ports: PortMap = BTreeMap::new();
    let mut setupdi_ok = false;

    let hdev = unsafe {
        SetupDiGetClassDevsW(
            Some(&GUID_DEVINTERFACE_COMPORT),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };

    if let Ok(hdev) = hdev {
        setupdi_ok = true;
        let mut index = 0u32;
        loop {
            let mut interface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };

            let found = unsafe {
                SetupDiEnumDeviceInterfaces(
                    hdev,
                    None,
                    &GUID_DEVINTERFACE_COMPORT,
                    index,
                    &mut interface,
                )
            };
            if found.is_err() {
                break;
            }
            index += 1;

            // 第一遍拿所需缓冲区大小。
            let mut required = 0u32;
            let _ = unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    hdev,
                    &interface,
                    None,
                    0,
                    Some(&mut required),
                    None,
                )
            };
            if required == 0 {
                continue;
            }

            // 用 u32 分配保证指针对齐。
            let words = (required as usize).div_ceil(size_of::<u32>());
            let mut buffer = vec![0u32; words];
            let detail = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            unsafe {
                (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            }

            let mut dev_info = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };

            let ok = unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    hdev,
                    &interface,
                    Some(detail),
                    required,
                    None,
                    Some(&mut dev_info),
                )
            };
            if !ok.is_ok() {
                continue;
            }

            let Some(name) =
                (unsafe { read_port_name(hdev, &dev_info) }).and_then(|raw| parse_com_port(&raw))
            else {
                continue;
            };

            let description = unsafe { read_string_property(hdev, &dev_info, SPDRP_DEVICEDESC) }
                .filter(|s| !s.is_empty())
                .or_else(|| unsafe { read_string_property(hdev, &dev_info, SPDRP_FRIENDLYNAME) })
                .unwrap_or_default();

            ports.insert(name.clone(), Port { name, description });
        }

        let _ = unsafe { SetupDiDestroyDeviceInfoList(hdev) };
    }

    // 兜底：某些虚拟串口/驱动不一定注册 COM 设备接口。
    for name in unsafe { serialcomm_port_names() } {
        ports.entry(name.clone()).or_insert(Port {
            name,
            description: String::new(),
        });
    }

    if !setupdi_ok && ports.is_empty() {
        return Err(ScanError(
            "SetupDiGetClassDevs 失败，且 SERIALCOMM 中也没有串口".into(),
        ));
    }

    Ok(ports)
}

/// 读取 `HKLM\HARDWARE\DEVICEMAP\SERIALCOMM` 里的所有 COM 口名。
unsafe fn serialcomm_port_names() -> Vec<String> {
    let mut names = Vec::new();
    let mut key = HKEY::default();

    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!("HARDWARE\\DEVICEMAP\\SERIALCOMM"),
            Some(0),
            KEY_READ,
            &mut key,
        )
    };
    if opened.is_err() {
        return names;
    }

    let mut index = 0u32;
    loop {
        let mut name = [0u16; 256];
        let mut name_len = name.len() as u32;
        let mut data = [0u8; 512];
        let mut data_len = data.len() as u32;
        let mut value_type = 0u32;

        let status = unsafe {
            RegEnumValueW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut value_type),
                Some(data.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if status.is_err() {
            break;
        }
        index += 1;

        if REG_VALUE_TYPE(value_type) == REG_SZ {
            let value = utf16_from_bytes(&data[..data_len as usize]);
            if let Some(name) = parse_com_port(&value) {
                names.push(name);
            }
        }
    }

    let _ = unsafe { RegCloseKey(key) };
    names
}

/// 从设备注册表键读 `PortName`（如 `COM3`）。
unsafe fn read_port_name(
    hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    dev_info: &SP_DEVINFO_DATA,
) -> Option<String> {
    let key = unsafe {
        SetupDiOpenDevRegKey(hdev, dev_info, DICS_FLAG_GLOBAL.0, 0, DIREG_DEV, KEY_READ.0)
    };
    let key = match key {
        Ok(key) if !key.is_invalid() => key,
        _ => return None,
    };

    let mut buffer = [0u8; 512];
    let mut size = buffer.len() as u32;
    let mut value_type = REG_VALUE_TYPE::default();

    let status = unsafe {
        RegQueryValueExW(
            key,
            w!("PortName"),
            None,
            Some(&mut value_type),
            Some(buffer.as_mut_ptr()),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(key) };

    if status.is_err() || size == 0 {
        return None;
    }

    let text = utf16_from_bytes(&buffer[..(size as usize).min(buffer.len())]);
    let text = text.trim_matches('\0').trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

/// 读取设备字符串属性（自动处理所需长度）。
unsafe fn read_string_property(
    hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    dev_info: &SP_DEVINFO_DATA,
    property: SETUP_DI_REGISTRY_PROPERTY,
) -> Option<String> {
    let mut required = 0u32;
    let mut value_type = 0u32;
    let _ = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            hdev,
            dev_info,
            property,
            Some(&mut value_type),
            None,
            Some(&mut required),
        )
    };
    if required == 0 {
        return None;
    }

    // 多留 2 字节，保证末尾 NUL。
    let mut buffer = vec![0u8; required as usize + 2];
    let mut got = 0u32;
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            hdev,
            dev_info,
            property,
            Some(&mut value_type),
            Some(&mut buffer),
            Some(&mut got),
        )
    };
    if !ok.is_ok() && got == 0 {
        return None;
    }

    let len = if got == 0 { required } else { got };
    let text = utf16_from_bytes(&buffer[..(len as usize).min(buffer.len())]);
    let text = text.trim_matches('\0').trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

/// 把字节缓冲按 UTF-16LE 解析成字符串，遇到 NUL 停止。
fn utf16_from_bytes(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_parsing_stops_at_nul() {
        let mut bytes = Vec::new();
        for unit in "COM3"
            .encode_utf16()
            .chain(std::iter::once(0))
            .chain("垃圾".encode_utf16())
        {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(utf16_from_bytes(&bytes), "COM3");
    }

    /// 真机冒烟测试：`cargo test -- --ignored`。
    #[test]
    #[ignore = "需要真实 Windows 串口环境"]
    fn scan_smoke() {
        let result = scan_ports();
        assert!(result.is_ok(), "扫描失败: {result:?}");
        for (name, port) in result.unwrap() {
            println!("{name} -> {}", port.display());
        }
    }
}
