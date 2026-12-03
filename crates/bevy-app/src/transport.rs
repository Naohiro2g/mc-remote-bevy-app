//! `/ws/sync` WebSocket transport with bidirectional text frames and 4-second reconnect.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportStatus {
    Connecting,
    Online,
    OfflineReconnecting,
}

impl TransportStatus {
    pub fn key(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Online => "online",
            Self::OfflineReconnecting => "offline",
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn label_en(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting...",
            Self::Online => "Online (syncing)",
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
    use std::io::ErrorKind;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Duration;

    use tungstenite::stream::MaybeTlsStream;

    use super::{RECONNECT_DELAY_SECS, TransportEvent, TransportStatus};

    pub struct SyncTransport {
        url: String,
        status: TransportStatus,
        in_flight: bool,
        next_reconnect_at: f64,
        rx: Option<Receiver<TransportEvent>>,
        tx_out: Option<Sender<String>>,
    }

    impl SyncTransport {
        pub fn new(url: String) -> Self {
            let mut this = Self {
                url,
                status: TransportStatus::Connecting,
                in_flight: false,
                next_reconnect_at: 0.0,
                rx: None,
                tx_out: None,
            };
            this.start_connect(0.0);
            this
        }

        pub fn status(&self) -> TransportStatus {
            self.status
        }

        pub fn send_text(&mut self, payload: &str) -> bool {
            if self.status != TransportStatus::Online {
                return false;
            }
            if let Some(tx) = &self.tx_out {
                return tx.send(payload.to_owned()).is_ok();
            }
            false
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
                self.tx_out = None;
            }

            if !self.in_flight && elapsed_secs >= self.next_reconnect_at {
                self.start_connect(elapsed_secs);
            }

            events
        }

        fn start_connect(&mut self, _elapsed_secs: f64) {
            self.status = TransportStatus::Connecting;
            self.in_flight = true;
            let (tx, rx) = mpsc::channel();
            let (tx_out, rx_out) = mpsc::channel::<String>();
            self.rx = Some(rx);
            self.tx_out = Some(tx_out);
            let url = self.url.clone();

            thread::spawn(move || match tungstenite::connect(&url) {
                Ok((mut socket, _response)) => {
                    let timeout = Some(Duration::from_millis(25));
                    match socket.get_ref() {
                        MaybeTlsStream::Plain(s) => {
                            let _ = s.set_read_timeout(timeout);
                        }
                        MaybeTlsStream::Rustls(tls) => {
                            let _ = tls.sock.set_read_timeout(timeout);
                        }
                        _ => {}
                    }
                    let _ = tx.send(TransportEvent::Opened);
                    loop {
                        while let Ok(outbound) = rx_out.try_recv() {
                            if let Err(err) =
                                socket.send(tungstenite::Message::Text(outbound.into()))
                            {
                                let _ = tx.send(TransportEvent::Closed(err.to_string()));
                                return;
                            }
                        }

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
                            Err(tungstenite::Error::Io(ref io_err))
                                if io_err.kind() == ErrorKind::WouldBlock
                                    || io_err.kind() == ErrorKind::TimedOut => {}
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
            this.start_connect(0.0);
            this
        }

        pub fn status(&self) -> TransportStatus {
            self.status
        }

        pub fn send_text(&mut self, payload: &str) -> bool {
            if self.status != TransportStatus::Online {
                return false;
            }
            if let Some(ws) = &self.socket {
                return ws.send_with_str(payload).is_ok();
            }
            false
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
                self.start_connect(elapsed_secs);
            }

            events
        }

        fn start_connect(&mut self, elapsed_secs: f64) {
            self.close_socket();
            self.status = TransportStatus::Connecting;
            self.in_flight = true;

            let ws = match WebSocket::new(&self.url) {
                Ok(ws) => ws,
                Err(err) => {
                    self.status = TransportStatus::OfflineReconnecting;
                    self.in_flight = false;
                    self.next_reconnect_at = elapsed_secs + RECONNECT_DELAY_SECS;
                    self.queue
                        .borrow_mut()
                        .push_back(TransportEvent::Closed(format!(
                            "WebSocket init failed: {err:?}"
                        )));
                    return;
                }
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
