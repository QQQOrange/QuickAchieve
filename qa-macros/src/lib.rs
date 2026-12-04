//! 替代 `#[tauri::command]` / `generate_handler!` 的垫层宏。
//!
//! 原项目的 152 个命令签名只有一种特殊参数（`AppHandle`），其余都是普通 serde
//! 可反序列化类型，所以这里不需要做复杂的类型推导：
//!
//! - `AppHandle`  → 从上下文取
//! - 其它任何类型 → 从 JSON 里按「驼峰优先、下划线兜底」取名后反序列化
//!
//! 生成的 invoker 统一签名：
//! `fn(&Ctx, &serde_json::Value) -> Result<serde_json::Value, String>`

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::{format_ident, quote};
use syn::{
    parse_macro_input, punctuated::Punctuated, FnArg, ItemFn, Pat, Path, ReturnType, Token, Type,
};

fn is_app_handle(ty: &Type) -> bool {
    if let Type::Path(tp) = ty {
        if let Some(last) = tp.path.segments.last() {
            return last.ident == "AppHandle";
        }
    }
    false
}

/// 参数类型是不是 `crate::t::Ctx`（命令的调用上下文）。
///
/// ⚠ v3.0.5 新增。以前只有 `AppHandle` 是特殊注入的，命令**拿不到"是谁在调我"**
/// —— 于是 `get_config` 只能把整份配置（含 OCR Key / WebDAV 密码 / GitHub 令牌
/// / 备份密码）原样吐给**任何一个**窗口。配置广播（`broadcast`）已经改成按窗口
/// 脱敏了，但前端每个页面开机都会自己 `invoke('get_config')` 再要一份，
/// 那条路不堵上就等于白改。
///
/// 有了 `Ctx` 之后 `get_config` 能读 `ctx.label()`，按调用方决定给不给真凭据。
/// 与 `AppHandle` 一样走"从上下文取"，不参与 JSON 反序列化。
fn is_ctx(ty: &Type) -> bool {
    if let Type::Path(tp) = ty {
        if let Some(last) = tp.path.segments.last() {
            return last.ident == "Ctx";
        }
    }
    false
}

/// 返回值是不是 `Result<_, _>`
fn is_result(rt: &ReturnType) -> bool {
    if let ReturnType::Type(_, ty) = rt {
        if let Type::Path(tp) = &**ty {
            if let Some(last) = tp.path.segments.last() {
                return last.ident == "Result";
            }
        }
    }
    false
}

fn to_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut up = false;
    for ch in s.chars() {
        if ch == '_' {
            up = true;
        } else if up {
            out.extend(ch.to_uppercase());
            up = false;
        } else {
            out.push(ch);
        }
    }
    out
}

#[proc_macro_attribute]
pub fn command(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let f = parse_macro_input!(item as ItemFn);
    let name = &f.sig.ident;
    let inv = format_ident!("__qs_invoke_{}", name);
    let is_async = f.sig.asyncness.is_some();

    let mut prelude = Vec::new();
    let mut ids = Vec::new();

    for arg in &f.sig.inputs {
        let FnArg::Typed(pt) = arg else { continue };
        let Pat::Ident(pi) = &*pt.pat else { continue };
        let ident = &pi.ident;
        let key = ident.to_string();
        let ty = &pt.ty;
        ids.push(ident.clone());
        if is_app_handle(ty) {
            prelude.push(quote! {
                let #ident: #ty = __ctx.app().clone();
            });
        } else if is_ctx(ty) {
            // ⚠ v3.0.5：`Ctx` 本身是 Clone（内部只有 AppHandle + label 两个字段），
            // 直接克隆一份给命令用，命令拿 `ctx.label()` 就能知道是谁在调。
            prelude.push(quote! {
                let #ident: #ty = __ctx.clone();
            });
        } else {
            let camel = to_camel(&key);
            prelude.push(quote! {
                let #ident: #ty = crate::t::arg(__args, #camel, #key)?;
            });
        }
    }

    let call = if is_async {
        quote! { crate::t::block_on(#name(#(#ids),*)) }
    } else {
        quote! { #name(#(#ids),*) }
    };

    let ret = if is_result(&f.sig.output) {
        quote! {
            match #call {
                Ok(v) => Ok(crate::t::to_value(v)),
                Err(e) => Err(::std::string::ToString::to_string(&e)),
            }
        }
    } else if matches!(&f.sig.output, ReturnType::Default) {
        quote! {
            #call;
            Ok(serde_json::Value::Null)
        }
    } else {
        quote! { Ok(crate::t::to_value(#call)) }
    };

    let _ = Span::call_site();
    let reg = format_ident!("__qs_reg_{}", name);
    let name_str = name.to_string();
    let out = quote! {
        #f

        #[allow(non_snake_case, unused_variables)]
        pub fn #inv(
            __ctx: &crate::t::Ctx,
            __args: &serde_json::Value,
        ) -> ::std::result::Result<serde_json::Value, String> {
            #(#prelude)*
            #ret
        }

        #[allow(non_snake_case)]
        pub fn #reg() -> (&'static str, crate::t::Invoker, bool) {
            /* ⚠ v2.23.13：第三个字段 = **这个命令是不是 async**。
             *
             * 运行时据此决定"要不要丢到工作线程去跑"。以前这个信息在注册时
             * 就丢了，于是 async 命令照样在主线程上 `block_on` —— 翻译、
             * 重新识别（网络，25~90 秒）期间整个界面冻结，连"正在识别…"
             * 都刷不出来。 */
            (#name_str, #inv as crate::t::Invoker, #is_async)
        }
    };
    out.into()
}

#[proc_macro]
pub fn generate_handler(input: TokenStream) -> TokenStream {
    let paths = parse_macro_input!(input with Punctuated::<Path, Token![,]>::parse_terminated);
    /* v3.0.3：原来只取路径的**最后一段**，生成一个裸标识符 `__qs_reg_<名字>`。
     *
     * 那样写的副作用是：命令只能待在 `generate_handler!` 所在的模块里（或者靠
     * `use xxx::*` 把注册函数一起搬进来）。main.rs 按域拆分之后，命令壳搬进了
     * `src/shortcuts.rs` 之类的独立模块，再靠 glob 引入注册函数既看不出依赖、
     * 又容易和 main.rs 自己的同名项撞车。
     *
     * 现在保留**整条路径**、只把最后一段换成 `__qs_reg_` 前缀：
     *   `shortcut_add`                  → `__qs_reg_shortcut_add`（行为不变）
     *   `shortcuts::shortcut_add`       → `shortcuts::__qs_reg_shortcut_add`
     *   `crate::shortcuts::shortcut_add`→ `crate::shortcuts::__qs_reg_shortcut_add`
     * 两种写法都能编，命令表那一份长列表不用整体重排。 */
    let regs: Vec<Path> = paths
        .iter()
        .filter_map(|p| {
            let mut p = p.clone();
            let last = p.segments.last_mut()?;
            last.ident = format_ident!("__qs_reg_{}", last.ident);
            last.arguments = syn::PathArguments::None;
            Some(p)
        })
        .collect();
    quote! { vec![#(#regs()),*] }.into()
}
