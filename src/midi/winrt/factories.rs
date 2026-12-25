//! The projection's static methods cache agile factory pointers process-wide.
//! Our last MTA may exit between searches. Acquire the same projected interfaces
//! locally so no cached factory is reused across that boundary.
use windows::{
    Devices::{
        Bluetooth::{BluetoothLEDevice, IBluetoothLEDeviceStatics, IBluetoothLEDeviceStatics2},
        Enumeration::{
            DeviceInformation, DeviceInformationCollection, DeviceInformationKind, DeviceWatcher,
            IDeviceInformationStatics, IDeviceInformationStatics2,
        },
        Midi::{IMidiInPortStatics, IMidiOutPort, IMidiOutPortStatics, MidiInPort, MidiOutPort},
    },
    Storage::Streams::{DataReader, DataWriter, IBuffer, IDataReaderStatics},
    core::{
        HSTRING, Interface, Result, factory,
        imp::{IGenericFactory, from_abi},
    },
};
use windows_collections::IIterable;
use windows_future::IAsyncOperation;

// As in windows 0.101's generated methods, the HSTRING ABI is a borrowed
// handle. No ownership is transferred to the callee.
fn handle(s: &HSTRING) -> *mut std::ffi::c_void {
    unsafe { std::mem::transmute_copy(s) }
}
macro_rules! invoke {
    ($class:ty,$interface:ty,$method:ident $(,$arg:expr)*) => {{
        let f=factory::<$class,$interface>()?;
        let mut out=std::ptr::null_mut();
        // SAFETY: the projected vtable fixes the calling convention. Each
        // wrapper below uses the method's exact parameter and return types;
        // inputs outlive the call, only a successful owned result is adopted.
        unsafe{
            (f.vtable().$method)(f.as_raw(),$($arg,)* &mut out).ok()?;
            from_abi(out)
        }
    }};
}
pub(super) fn selector(direction: Option<super::Direction>) -> Result<HSTRING> {
    let mut out = std::ptr::null_mut();
    // SAFETY: all three selectors return an owned HSTRING on success.
    unsafe {
        match direction {
            Some(super::Direction::Input) => {
                let f = factory::<MidiInPort, IMidiInPortStatics>()?;
                (f.vtable().GetDeviceSelector)(f.as_raw(), &mut out)
            }
            Some(super::Direction::Output) => {
                let f = factory::<MidiOutPort, IMidiOutPortStatics>()?;
                (f.vtable().GetDeviceSelector)(f.as_raw(), &mut out)
            }
            None => {
                let f = factory::<BluetoothLEDevice, IBluetoothLEDeviceStatics2>()?;
                (f.vtable().GetDeviceSelectorFromPairingState)(f.as_raw(), true, &mut out)
            }
        }
        .ok()?;
        Ok(std::mem::transmute::<*mut std::ffi::c_void, HSTRING>(out))
    }
}
pub(super) fn watcher(
    filter: &HSTRING,
    props: IIterable<HSTRING>,
    ble: bool,
) -> Result<DeviceWatcher> {
    if ble {
        invoke!(
            DeviceInformation,
            IDeviceInformationStatics2,
            CreateWatcherWithKindAqsFilterAndAdditionalProperties,
            handle(filter),
            props.as_raw(),
            DeviceInformationKind::AssociationEndpoint
        )
    } else {
        invoke!(
            DeviceInformation,
            IDeviceInformationStatics,
            CreateWatcherAqsFilterAndAdditionalProperties,
            handle(filter),
            props.as_raw()
        )
    }
}
pub(super) fn find(
    filter: &HSTRING,
    props: IIterable<HSTRING>,
    ble: bool,
) -> Result<IAsyncOperation<DeviceInformationCollection>> {
    if ble {
        invoke!(
            DeviceInformation,
            IDeviceInformationStatics2,
            FindAllAsyncWithKindAqsFilterAndAdditionalProperties,
            handle(filter),
            props.as_raw(),
            DeviceInformationKind::AssociationEndpoint
        )
    } else {
        invoke!(
            DeviceInformation,
            IDeviceInformationStatics,
            FindAllAsyncAqsFilterAndAdditionalProperties,
            handle(filter),
            props.as_raw()
        )
    }
}
pub(super) fn input(id: &HSTRING) -> Result<IAsyncOperation<MidiInPort>> {
    invoke!(MidiInPort, IMidiInPortStatics, FromIdAsync, handle(id))
}
pub(super) fn output(id: &HSTRING) -> Result<IAsyncOperation<IMidiOutPort>> {
    invoke!(MidiOutPort, IMidiOutPortStatics, FromIdAsync, handle(id))
}
pub(super) fn monitor(id: &HSTRING) -> Result<IAsyncOperation<BluetoothLEDevice>> {
    invoke!(
        BluetoothLEDevice,
        IBluetoothLEDeviceStatics,
        FromIdAsync,
        handle(id)
    )
}
pub(super) fn reader(buffer: &IBuffer) -> Result<DataReader> {
    invoke!(DataReader, IDataReaderStatics, FromBuffer, buffer.as_raw())
}
pub(super) fn writer() -> Result<DataWriter> {
    factory::<DataWriter, IGenericFactory>()?.ActivateInstance()
}
