//! Scoped ambient values. No RefCell borrow survives user code.
use std::cell::RefCell;

pub(crate) struct ScopeStack<T>(RefCell<Vec<T>>);
type StackDispatch<S> = fn(&mut dyn FnMut(&S));
impl<T> ScopeStack<T> {
    pub(crate) const fn new() -> Self {
        Self(RefCell::new(Vec::new()))
    }
    /// Enter through a concrete framework-owned TLS dispatcher. Generic app code
    /// never names the TLS key; the existing borrowed guard still restores it.
    pub(crate) fn run_with<R>(dispatch: StackDispatch<Self>, value: T, f: impl FnOnce() -> R) -> R {
        let mut pending = Some((value, f));
        let mut result = None;
        dispatch(&mut |stack| {
            let (value, f) = pending.take().expect("scope dispatcher called twice");
            result = Some(stack.run(value, f));
        });
        result.expect("scope dispatcher did not run")
    }
    pub(crate) fn run<R>(&self, value: T, f: impl FnOnce() -> R) -> R {
        self.0.borrow_mut().push(value);
        struct Pop<'a, T>(&'a ScopeStack<T>);
        impl<T> Drop for Pop<'_, T> {
            fn drop(&mut self) {
                let _value = self.0 .0.borrow_mut().pop();
            }
        }
        let _pop = Pop(self);
        f()
    }
    pub(crate) fn with_top<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        f(self.0.borrow().last())
    }
}
impl<T: Clone> ScopeStack<T> {
    pub(crate) fn top(&self) -> Option<T> {
        self.with_top(|value| value.cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lower_e_tls_dispatch_keeps_the_guard_and_unwinds_nested_entry() {
        thread_local! { static STACK: ScopeStack<i32> = const { ScopeStack::new() }; }
        fn dispatch(f: &mut dyn FnMut(&ScopeStack<i32>)) {
            STACK.with(f);
        }
        ScopeStack::run_with(dispatch, 1, || {
            assert_eq!(STACK.with(ScopeStack::top), Some(1));
            let result = std::panic::catch_unwind(|| {
                ScopeStack::run_with(dispatch, 2, || {
                    assert_eq!(STACK.with(ScopeStack::top), Some(2));
                    panic!("dispatch unwind witness");
                })
            });
            assert!(result.is_err());
            assert_eq!(STACK.with(ScopeStack::top), Some(1));
        });
        assert_eq!(STACK.with(ScopeStack::top), None);
    }
    #[test]
    fn lower_e_scopes_restore_nested_values_and_unwind_without_cross_stack_leaks() {
        let a = ScopeStack::new();
        let b = ScopeStack::new();
        assert_eq!(a.top(), None);
        a.run(1, || {
            b.run(9, || {
                assert_eq!(a.top(), Some(1));
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    a.run(2, || {
                        assert_eq!(a.top(), Some(2));
                        assert_eq!(b.top(), Some(9));
                        panic!("unwind witness");
                    })
                }));
                assert!(result.is_err());
                assert_eq!(a.top(), Some(1));
                assert_eq!(b.top(), Some(9));
            });
            assert_eq!(b.top(), None);
        });
        assert_eq!(a.top(), None);
    }
}
