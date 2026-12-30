//! Per-operation progress observers. Callers without an observer pay no I/O cost.
use serde::Serialize;
use std::{
    cell::RefCell,
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub phase: String,
    pub label: String,
    pub completed: Option<u64>,
    pub total: Option<u64>,
    pub unit: String,
    pub action_id: Option<String>,
}
#[derive(Default)]
struct State {
    observer: Option<Box<dyn Fn(Event)>>,
    action: Option<String>,
    last: Option<(String, Instant)>,
}
thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

/// Restores the previous observer even when work unwinds.
pub struct Observer(Option<State>);
impl Drop for Observer {
    fn drop(&mut self) {
        STATE.with(|s| *s.borrow_mut() = self.0.take().unwrap_or_default());
    }
}
pub fn observe(observer: impl Fn(Event) + 'static) -> Observer {
    Observer(Some(STATE.with(|s| {
        s.replace(State {
            observer: Some(Box::new(observer)),
            ..State::default()
        })
    })))
}
pub struct Action(Option<String>);
impl Drop for Action {
    fn drop(&mut self) {
        STATE.with(|s| {
            s.borrow_mut().action = self.0.take();
        });
    }
}
pub fn action(id: &str) -> Action {
    Action(STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.last = None;
        s.action.replace(id.into())
    }))
}
pub fn report(
    phase: &str,
    label: impl Into<String>,
    completed: Option<u64>,
    total: Option<u64>,
    unit: &str,
) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.observer.is_none() {
            return;
        }
        let label = label.into();
        let key = format!("{phase}:{label}");
        let terminal = completed.zip(total).is_some_and(|(n, t)| n >= t);
        if !terminal
            && s.last
                .as_ref()
                .is_some_and(|(k, at)| k == &key && at.elapsed() < Duration::from_millis(150))
        {
            return;
        }
        s.last = Some((key, Instant::now()));
        let event = Event {
            phase: phase.into(),
            label,
            completed,
            total,
            unit: unit.into(),
            action_id: s.action.clone(),
        };
        if let Some(observer) = &s.observer {
            observer(event);
        }
    });
}
pub fn phase(label: impl Into<String>) {
    report("working", label, None, None, "");
}
pub fn file(phase: &str, path: &Path, completed: u64, total: u64) {
    report(
        phase,
        format!(
            "{} · {}",
            if phase == "hashing" {
                "Checking file"
            } else {
                "Copying file"
            },
            path.display()
        ),
        Some(completed),
        Some(total),
        "bytes",
    );
}
pub fn copy(
    input: &mut impl Read,
    output: &mut impl Write,
    path: &Path,
    total: u64,
) -> std::io::Result<u64> {
    let mut buffer = vec![0; 1024 * 1024];
    let mut completed = 0;
    file("copying", path, 0, total);
    loop {
        let count = match input.read(&mut buffer) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count])?;
        completed += count as u64;
        file("copying", path, completed, total);
    }
    Ok(completed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, rc::Rc};

    #[test]
    fn measured_copy_reports_bytes_and_restores_action_context() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let captured = events.clone();
        let _observer = observe(move |event| captured.borrow_mut().push(event));
        let input = vec![7; 2 * 1024 * 1024 + 31];
        let mut output = Vec::new();
        {
            let _action = action("copy-action");
            let bytes = copy(
                &mut Cursor::new(&input),
                &mut output,
                Path::new("model.gguf"),
                input.len() as u64,
            )
            .unwrap();
            assert_eq!(bytes, input.len() as u64);
        }
        phase("Next operation");
        assert_eq!(output, input);
        let events = events.borrow();
        let complete = events
            .iter()
            .find(|event| event.completed == Some(input.len() as u64))
            .unwrap();
        assert_eq!(complete.total, Some(input.len() as u64));
        assert_eq!(complete.action_id.as_deref(), Some("copy-action"));
        assert!(events.last().unwrap().action_id.is_none());
        assert!(events.last().unwrap().total.is_none());
    }

    #[test]
    fn observers_are_thread_local_and_restored_after_failure() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let captured = events.clone();
        let _observer = observe(move |event| captured.borrow_mut().push(event));
        std::thread::spawn(|| phase("Other job")).join().unwrap();
        let _ = std::panic::catch_unwind(|| {
            let _temporary = observe(|_| {});
            panic!("interrupted job");
        });
        phase("Original observer restored");
        assert_eq!(events.borrow().len(), 1);
        assert_eq!(events.borrow()[0].label, "Original observer restored");
    }
}
