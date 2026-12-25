//! WebUIから`chrome.webview.hostObjects`として呼び出されるCOMオブジェクト。
//!
//! 名前と値をやり取りするだけの窓口で、処理は[`bridge`]が行う。

use std::slice;

use windows::Win32::Foundation::{
    DISP_E_BADPARAMCOUNT, DISP_E_EXCEPTION, DISP_E_MEMBERNOTFOUND, DISP_E_TYPEMISMATCH,
    DISP_E_UNKNOWNNAME, E_NOTIMPL, E_OUTOFMEMORY,
};
use windows::Win32::System::Com::{
    DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS,
    EXCEPINFO, IDispatch, IDispatch_Impl, ITypeInfo,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayCreateVector, SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::{
    VAR_CHANGE_FLAGS, VARENUM, VARIANT, VT_ARRAY, VT_BOOL, VT_BSTR, VT_EMPTY, VT_I4, VT_NULL,
    VT_R8, VT_UI4, VariantChangeType,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::core::{BSTR, GUID, PCWSTR, Result, implement};

use super::{guard, host};
use crate::bridge::{self, Access, BridgeError, HostObject, HostValue};
use crate::core::keys::Modifiers;

const FIRST_MEMBER_ID: i32 = 0x400;

#[implement(IDispatch)]
struct Dispatch {
    object: HostObject,
}

/// WebView2に登録できる形にする。
pub fn to_variant(object: HostObject) -> VARIANT {
    IDispatch::from(Dispatch { object }).into()
}

impl IDispatch_Impl for Dispatch_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }

    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        names: *const PCWSTR,
        count: u32,
        _: u32,
        ids: *mut i32,
    ) -> Result<()> {
        // 引数の名前を指定した呼び出しには対応しない
        if count != 1 || names.is_null() || ids.is_null() {
            return Err(DISP_E_UNKNOWNNAME.into());
        }
        let name = unsafe { (*names).to_string() }.unwrap_or_default();
        let index = self.object.members().position(|member| member == name);
        let index = index.ok_or(DISP_E_UNKNOWNNAME)?;
        unsafe { ids.write(FIRST_MEMBER_ID + index as i32) };
        Ok(())
    }

    fn Invoke(
        &self,
        id: i32,
        _: *const GUID,
        _: u32,
        flags: DISPATCH_FLAGS,
        params: *const DISPPARAMS,
        result: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> Result<()> {
        let access = match flags {
            DISPATCH_METHOD => Access::Call,
            DISPATCH_PROPERTYGET => Access::Get,
            DISPATCH_PROPERTYPUT => Access::Put,
            _ => return Err(DISP_E_MEMBERNOTFOUND.into()),
        };
        let name = usize::try_from(id - FIRST_MEMBER_ID)
            .ok()
            .and_then(|index| self.object.members().nth(index))
            .ok_or(DISP_E_MEMBERNOTFOUND)?;
        let args = unsafe { arguments(params) };
        let keys = modifiers();
        let value = guard(|| {
            host()
                .state
                .write(|state| bridge::invoke(state, self.object, access, name, &args, keys))
        })
        .ok_or(DISP_E_EXCEPTION)?
        .map_err(|error| match error {
            BridgeError::UnknownMember => DISP_E_MEMBERNOTFOUND,
            BridgeError::WrongArgumentCount => DISP_E_BADPARAMCOUNT,
            BridgeError::WrongArgumentType => DISP_E_TYPEMISMATCH,
        })?;
        if !result.is_null() {
            unsafe { result.write(from_host_value(value)?) };
        }
        Ok(())
    }
}

/// マウスの操作中に押されている修飾キー。
///
/// キーの入力はWebView2のプロセスに届くので、このスレッドの入力状態ではなく実際の状態を調べる。
fn modifiers() -> Modifiers {
    let is_pressed = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    Modifiers {
        shift: is_pressed(VK_SHIFT),
        alt: is_pressed(VK_MENU),
        ctrl: is_pressed(VK_CONTROL),
    }
}

unsafe fn arguments(params: *const DISPPARAMS) -> Vec<HostValue> {
    let Some(params) = (unsafe { params.as_ref() }) else {
        return Vec::new();
    };
    if params.rgvarg.is_null() {
        return Vec::new();
    }
    let args = unsafe { slice::from_raw_parts(params.rgvarg, params.cArgs as usize) };
    // 引数は逆の順番で渡される
    args.iter().rev().map(to_host_value).collect()
}

fn to_host_value(value: &VARIANT) -> HostValue {
    let content = unsafe { &value.Anonymous.Anonymous };
    let data = &content.Anonymous;
    match content.vt {
        VT_EMPTY | VT_NULL => HostValue::Empty,
        VT_BOOL => HostValue::Bool(unsafe { data.boolVal }.as_bool()),
        VT_I4 => HostValue::Int(unsafe { data.lVal }),
        VT_UI4 => HostValue::UInt(unsafe { data.ulVal }),
        VT_R8 => HostValue::Real(unsafe { data.dblVal }),
        VT_BSTR => HostValue::Text(unsafe { &data.bstrVal }.to_string()),
        _ => {
            let mut number = VARIANT::default();
            match unsafe { VariantChangeType(&mut number, value, VAR_CHANGE_FLAGS(0), VT_R8) } {
                Ok(()) => to_host_value(&number),
                Err(_) => HostValue::Empty,
            }
        }
    }
}

fn from_host_value(value: HostValue) -> Result<VARIANT> {
    Ok(match value {
        HostValue::Empty => VARIANT::default(),
        HostValue::Bool(value) => value.into(),
        HostValue::Int(value) => value.into(),
        HostValue::UInt(value) => value.into(),
        HostValue::Real(value) => value.into(),
        HostValue::Text(value) => BSTR::from(value).into(),
        HostValue::Reals(values) => array(VT_R8, &values)?,
        HostValue::Ids(values) => array(VT_UI4, &values)?,
        HostValue::Object(object) => to_variant(object),
    })
}

/// `element`は`T`に対応する型でなければならない。
fn array<T: Copy>(element: VARENUM, values: &[T]) -> Result<VARIANT> {
    let mut result = VARIANT::default();
    unsafe {
        let array = SafeArrayCreateVector(element, 0, values.len() as u32);
        if array.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        // 以降で失敗しても、配列は`result`と一緒に解放される
        let content = &mut result.Anonymous.Anonymous;
        content.vt = VT_ARRAY | element;
        content.Anonymous.parray = array;
        if !values.is_empty() {
            let mut data = std::ptr::null_mut();
            SafeArrayAccessData(array, &mut data)?;
            data.cast::<T>()
                .copy_from_nonoverlapping(values.as_ptr(), values.len());
            SafeArrayUnaccessData(array)?;
        }
    }
    Ok(result)
}
