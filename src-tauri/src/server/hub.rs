use tokio::sync::broadcast::Sender;

pub struct Hub {
    tx: Sender<String>,
}

impl Hub {
    pub fn new() -> Self {
        let (tx, _) = tokio::sync::broadcast::channel(64);
        Self { tx }
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<String> {
        self.tx.subscribe()
    }

    pub fn publish(&self, message: String) {
        let _ = self.tx.send(message);
    }
}
