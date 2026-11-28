//! `/ws/sync` WebSocket transport with automatic 4-second reconnect for both Native and Wasm.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportStatus {
    Connecting,
    Online,
    OfflineReconnecting,
}

impl TransportStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting...",
            Self::Online => "Online",
            Self::OfflineReconnecting => "Offline (reconnecting)",
        }
    }
}

#[derive(Clone, Debug)]
pub enum TransportEvent {
    Opened,
    Message(String),
    Closed(String),
}

const RECONNECT_DELAY_SECS: f64 = 4.0;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::sync::mpsc::{self, Receiver};
    use std::thread;

    use super::{RECONNECT_DELAY_SECS, TransportEvent, TransportStatus};

    pub struct SyncTransport {
        url: String,
        status: TransportStatus,
        in_flight: bool,
        next_reconnect_at: f64,
        rx: Option<Receiver<TransportEvent>>,
    }

    impl SyncTransport {
        pub fn new(url: String) -> Self {
            let mut this = Self {
                url,
                status: TransportStatus::Connecting,
                in_flight: false,
                next_reconnect_at: 0.0,
                rx: None,
            };
            this.start_connect();
            this
        }

        pub fn status(&self) -> TransportStatus {
            self.status
        }

        pub fn poll_events(&mut self, elapsed_secs: f64) -> Vec<TransportEvent> {
            let mut events = Vec::new();
            let mut disconnected = false;

            if let Some(rx) = &self.rx {
                while let Ok(ev) = rx.try_recv() {
                    match &ev {
                        TransportEvent::Opened => {
                            self.status = TransportStatus::Online;
                        }
                        TransportEvent::Closed(_) => {
                            self.status = TransportStatus::OfflineReconnecting;
                            self.in_flight = false;
                            self.next_reconnect_at = elapsed_secs + RECONNECT_DELAY_SECS;
                            disconnected = true;
                        }
                        TransportEvent::Message(_) => {}
                    }
                    events.push(ev);
                }
            }

            if disconnected {
                self.rx = None;
            }

            if !self.in_flight && elapsed_secs >= self.next_reconnect_at {
                self.start_connect();
            }

            events
        }

        fn start_connect(&mut self) {
            self.status = TransportStatus::Connecting;
            self.in_flight = true;
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            let url = self.url.clone();

            thread::spawn(move || match tungstenite::connect(&url) {
                Ok((mut socket, _response)) => {
                    let _ = tx.send(TransportEvent::Opened);
                    loop {
                        match socket.read() {
                            Ok(tungstenite::Message::Text(text)) => {
                                if tx.send(TransportEvent::Message(text.to_string())).is_err() {
                                    break;
                                }
                            }
                            Ok(tungstenite::Message::Close(_)) => {
                                let _ = tx.send(TransportEvent::Closed("server closed".into()));
                                break;
                            }
                            Ok(_) => {}
                            Err(err) => {
                                let _ = tx.send(TransportEvent::Closed(err.to_string()));
                                break;
                            }
                        }
                    }
                }
                Err(err) => {
                    let _ = tx.send(TransportEvent::Closed(err.to_string()));
                }
            });
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{CloseEvent, ErrorEvent, Event, MessageEvent, WebSocket};

    use super::{RECONNECT_DELAY_SECS, TransportEvent, TransportStatus};

    pub struct SyncTransport {
        url: String,
        status: TransportStatus,
        in_flight: bool,
        next_reconnect_at: f64,
        queue: Rc<RefCell<VecDeque<TransportEvent>>>,
        socket: Option<WebSocket>,
        _closures: Vec<JsClosure>,
    }

    #[allow(dead_code)]
    enum JsClosure {
        Event(Closure<dyn FnMut(Event)>),
        Message(Closure<dyn FnMut(MessageEvent)>),
        Error(Closure<dyn FnMut(ErrorEvent)>),
        Close(Closure<dyn FnMut(CloseEvent)>),
    }

    impl SyncTransport {
        pub fn new(url: String) -> Self {
            let mut this = Self {
                url,
                status: TransportStatus::Connecting,
                in_flight: false,
                next_reconnect_at: 0.0,
                queue: Rc::new(RefCell::new(VecDeque::new())),
                socket: None,
                _closures: Vec::new(),
            };
            this.start_connect();
            this
        }

        pub fn status(&self) -> TransportStatus {
            self.status
        }

        pub fn poll_events(&mut self, elapsed_secs: f64) -> Vec<TransportEvent> {
            let mut events = Vec::new();
            let mut closed_now = false;

            while let Some(ev) = self.queue.borrow_mut().pop_front() {
                match &ev {
                    TransportEvent::Opened => {
                        self.status = TransportStatus::Online;
                    }
                    TransportEvent::Closed(_) => {
                        self.status = TransportStatus::OfflineReconnecting;
                        self.in_flight = false;
                        self.next_reconnect_at = elapsed_secs + RECONNECT_DELAY_SECS;
                        closed_now = true;
                    }
                    TransportEvent::Message(_) => {}
                }
                events.push(ev);
            }

            if closed_now {
                self.close_socket();
            }

            if !self.in_flight && elapsed_secs >= self.next_reconnect_at {
                self.start_connect();
            }

            events
        }

        fn start_connect(&mut self) {
            self.close_socket();
            self.status = TransportStatus::Connecting;
            self.in_flight = true;

            let Ok(ws) = WebSocket::new(&self.url) else {
                self.status = TransportStatus::OfflineReconnecting;
                self.in_flight = false;
                self.next_reconnect_at = RECONNECT_DELAY_SECS;
                return;
            };

            let q_open = Rc::clone(&self.queue);
            let on_open = Closure::<dyn FnMut(Event)>::new(move |_| {
                q_open.borrow_mut().push_back(TransportEvent::Opened);
            });
            ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));

            let q_msg = Rc::clone(&self.queue);
            let on_msg = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
                if let Some(text) = e.data().as_string() {
                    q_msg.borrow_mut().push_back(TransportEvent::Message(text));
                }
            });
            ws.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));

            let q_err = Rc::clone(&self.queue);
            let on_err = Closure::<dyn FnMut(ErrorEvent)>::new(move |e: ErrorEvent| {
                q_err
                    .borrow_mut()
                    .push_back(TransportEvent::Closed(e.message()));
            });
            ws.set_onerror(Some(on_err.as_ref().unchecked_ref()));

            let q_close = Rc::clone(&self.queue);
            let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |e: CloseEvent| {
                q_close
                    .borrow_mut()
                    .push_back(TransportEvent::Closed(format!("close code {}", e.code())));
            });
            ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));

            self._closures = vec![
                JsClosure::Event(on_open),
                JsClosure::Message(on_msg),
                JsClosure::Error(on_err),
                JsClosure::Close(on_close),
            ];
            self.socket = Some(ws);
        }

        fn close_socket(&mut self) {
            if let Some(ws) = self.socket.take() {
                ws.set_onopen(None);
                ws.set_onmessage(None);
                ws.set_onerror(None);
                ws.set_onclose(None);
                let _ = ws.close();
            }
            self._closures.clear();
        }
    }

    impl Drop for SyncTransport {
        fn drop(&mut self) {
            self.close_socket();
        }
    }
}

pub use imp::SyncTransport;
