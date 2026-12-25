use windows_sys::Win32::{Devices::DeviceAndDriverInstallation::*, Foundation::DEVPROPKEY};
pub(crate) fn property(path: &str, pid: u32, kind: u32) -> Result<Vec<u16>, CONFIGRET> {
    let path: Vec<_> = path.encode_utf16().chain([0]).collect();
    let key = DEVPROPKEY {
        fmtid: windows_sys::core::GUID::from_u128(0x3f114a6a_11fa_4bd0_9d2c_6b7780cd80ad),
        pid,
    };
    let mut data = vec![0u16; 2048];
    let mut size = (data.len() * 2) as u32;
    let mut ty = 0;
    let rc = unsafe {
        CM_Get_Device_Interface_PropertyW(
            path.as_ptr(),
            &key,
            &mut ty,
            data.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    checked(data, size, ty, kind, rc)
}

fn checked(
    mut data: Vec<u16>,
    size: u32,
    ty: u32,
    kind: u32,
    rc: CONFIGRET,
) -> Result<Vec<u16>, CONFIGRET> {
    if rc != CR_SUCCESS {
        return Err(rc);
    }
    if ty != kind
        || (kind == windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_UINT32 && size != 4)
        || !size.is_multiple_of(2)
        || size as usize / 2 > data.len()
    {
        return Err(CR_INVALID_DATA);
    }
    data.truncate(size as usize / 2);
    Ok(data)
}

#[test]
fn cm_type_and_byte_count_are_not_missing_properties() {
    use windows_sys::Win32::Devices::Properties::{DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING};
    let read = |ty, size, rc| checked(vec![65, 0, 0], size, ty, DEVPROP_TYPE_STRING, rc);
    assert_eq!(read(DEVPROP_TYPE_STRING, 4, CR_SUCCESS), Ok(vec![65, 0]));
    assert_eq!(read(0, 0, CR_NO_SUCH_VALUE), Err(CR_NO_SUCH_VALUE));
    for (ty, size) in [
        (DEVPROP_TYPE_GUID, 4),
        (DEVPROP_TYPE_STRING, 3),
        (DEVPROP_TYPE_STRING, 8),
    ] {
        assert_eq!(read(ty, size, CR_SUCCESS), Err(CR_INVALID_DATA));
    }
}

#[test]
fn group_property_requires_uint32_and_exact_size() {
    use windows_sys::Win32::Devices::Properties::{DEVPROP_TYPE_BYTE, DEVPROP_TYPE_UINT32};
    for (ty, size) in [
        (DEVPROP_TYPE_BYTE, 4),
        (DEVPROP_TYPE_UINT32, 3),
        (DEVPROP_TYPE_UINT32, 6),
    ] {
        assert!(checked(vec![0; 8], size, ty, DEVPROP_TYPE_UINT32, CR_SUCCESS).is_err());
    }
    assert_eq!(
        checked(
            vec![15, 0],
            4,
            DEVPROP_TYPE_UINT32,
            DEVPROP_TYPE_UINT32,
            CR_SUCCESS
        )
        .unwrap(),
        [15, 0]
    );
}
