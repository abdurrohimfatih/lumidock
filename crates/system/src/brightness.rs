//! Brightness of the built-in display, through WMI. External monitors are not covered.
//! Calls can take a while: use from a worker thread with COM initialized.

use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::{VARIANT, VariantToUInt32};
use windows::Win32::System::Wmi::*;
use windows::core::{BSTR, Result, w};

pub struct Panel {
    services: IWbemServices,
}

impl Panel {
    pub fn connect() -> Result<Self> {
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let none = BSTR::new();
            let services = locator.ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &none,
                &none,
                &none,
                0,
                &none,
                None,
            )?;
            CoSetProxyBlanket(
                &services,
                10, // RPC_C_AUTHN_WINNT
                0,  // RPC_C_AUTHZ_NONE
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            Ok(Self { services })
        }
    }

    /// The first object of a class; `None` on machines without a controllable display.
    fn first(&self, class: &str) -> Result<Option<IWbemClassObject>> {
        unsafe {
            let found = self.services.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(format!("SELECT * FROM {class}")),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let mut objects = [None];
            let mut count = 0;
            found.Next(WBEM_INFINITE, &mut objects, &mut count).ok()?;
            let [object] = objects;
            Ok(object)
        }
    }

    /// Percent, 0 to 100.
    pub fn get(&self) -> Result<Option<u8>> {
        let Some(object) = self.first("WmiMonitorBrightness")? else {
            return Ok(None);
        };
        let mut value = VARIANT::default();
        unsafe {
            object.Get(w!("CurrentBrightness"), 0, &mut value, None, None)?;
            Ok(Some(VariantToUInt32(&value)?.min(100) as u8))
        }
    }

    pub fn set(&self, percent: u8) -> Result<()> {
        let Some(instance) = self.first("WmiMonitorBrightnessMethods")? else {
            return Ok(());
        };
        unsafe {
            let mut path = VARIANT::default();
            instance.Get(w!("__PATH"), 0, &mut path, None, None)?;
            let path = BSTR::try_from(&path)?;

            let mut class = None;
            self.services.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                Some(&mut class),
                None,
            )?;
            let class = class.ok_or_else(windows::core::Error::empty)?;
            let mut signature = None;
            class.GetMethod(
                w!("WmiSetBrightness"),
                0,
                &mut signature,
                std::ptr::null_mut(),
            )?;
            let arguments = signature
                .ok_or_else(windows::core::Error::empty)?
                .SpawnInstance(0)?;
            // Seconds before Windows may take the brightness back.
            arguments.Put(w!("Timeout"), 0, &VARIANT::from(1i32), 0)?;
            arguments.Put(w!("Brightness"), 0, &VARIANT::from(percent.min(100)), 0)?;
            self.services.ExecMethod(
                &path,
                &BSTR::from("WmiSetBrightness"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                &arguments,
                None,
                None,
            )
        }
    }
}
