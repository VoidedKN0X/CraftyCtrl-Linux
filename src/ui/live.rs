// SPDX-License-Identifier: GPL-3.0-only
//! Keeps one Crafty WebSocket open while a screen wants it, reconnecting after 2, 4, 8 … up to 60 seconds,
//! and never while CraftyCtrl is locked (there's no token then). Events from a socket that was already
//! replaced are dropped.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::api::socket::{self, Socket, SocketEvent};
use crate::api::Api;
use crate::rt;

pub struct Live {
    api: Api,
    server_id: Option<String>,
    sock: RefCell<Option<Socket>>,
    wanted: Cell<bool>,
    failures: Cell<u32>,
    generation: Cell<u64>,
    reconnecting: Cell<bool>,
    on_event: RefCell<Option<Rc<dyn Fn(SocketEvent)>>>,
}

impl Live {
    pub fn new(api: Api, server_id: Option<String>) -> Rc<Self> {
        Rc::new(Self { api, server_id, sock: RefCell::new(None), wanted: Cell::new(false), failures: Cell::new(0), generation: Cell::new(0), reconnecting: Cell::new(false), on_event: RefCell::new(None) })
    }

    pub fn set_handler(&self, f: impl Fn(SocketEvent) + 'static) {
        self.on_event.replace(Some(Rc::new(f)));
    }

    /// Drops the handler (the screen closed: it holds the screen).
    pub fn clear_handler(&self) {
        self.on_event.replace(None);
    }

    pub fn is_open(&self) -> bool {
        self.sock.borrow().is_some()
    }

    pub fn start(self: &Rc<Self>) {
        self.wanted.set(true);
        if self.sock.borrow().is_some() || self.reconnecting.get() {
            return;
        }
        self.connect();
    }

    pub fn stop(&self) {
        self.wanted.set(false);
        self.generation.set(self.generation.get() + 1);
        self.sock.replace(None);
    }

    fn connect(self: &Rc<Self>) {
        let Some(token) = self.api.current_token() else {
            self.schedule();
            return;
        };
        let Some((s, rx)) = socket::connect(&self.api.base_url, self.server_id.as_deref(), token) else {
            self.failures.set(self.failures.get() + 1);
            self.schedule();
            return;
        };
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.sock.replace(Some(s));
        let weak = Rc::downgrade(self);
        rt::spawn_local(async move {
            while let Ok(ev) = rx.recv().await {
                let Some(me) = weak.upgrade() else { return };
                if me.generation.get() != generation || !me.wanted.get() {
                    return;
                }
                match &ev {
                    SocketEvent::Open => me.failures.set(0),
                    SocketEvent::Closed(_) => {
                        me.sock.replace(None);
                        me.failures.set(me.failures.get() + 1);
                    }
                    _ => {}
                }
                let closed = matches!(ev, SocketEvent::Closed(_));
                let h = me.on_event.borrow().clone();
                if let Some(h) = h {
                    h(ev);
                }
                if closed {
                    me.schedule();
                    return;
                }
            }
        });
    }

    fn schedule(self: &Rc<Self>) {
        if !self.wanted.get() || self.reconnecting.get() {
            return;
        }
        self.reconnecting.set(true);
        let wait = socket::backoff_ms(self.failures.get());
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(wait), move || {
            let Some(me) = weak.upgrade() else { return };
            me.reconnecting.set(false);
            if me.wanted.get() && me.sock.borrow().is_none() {
                me.connect();
            }
        });
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.wanted.set(false);
        self.sock.replace(None);
    }
}
