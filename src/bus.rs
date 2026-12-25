//! Asking other programs on Linux through D-Bus, with an end to every wait.

use std::future::Future;
use std::pin::{Pin, pin};
use std::task::Poll;
use std::time::Duration;
use zbus::connection::Builder;
use zbus::export::futures_core::Stream;
use zbus::{Connection, DynamicType, OwnedVariant, Type, Variant};

const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

pub struct Bus {
    to: Connection,
}

/// A thing in another program: who has it, and what it is called there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub of: String,
    pub path: String,
}

impl Bus {
    /// The one that all programs of this person share.
    pub fn session(patience: Duration) -> Result<Bus, String> {
        open(Builder::session(), patience)
    }

    pub fn at(address: &str, patience: Duration) -> Result<Bus, String> {
        open(Builder::address(address), patience)
    }

    /// The same bus for somebody else.
    pub fn same(bus: &Bus) -> Bus {
        Bus { to: bus.to.clone() }
    }

    /// What this program is called there.
    pub fn name(&self) -> Option<String> {
        self.to.unique_name().map(|name| name.to_string())
    }

    pub fn connection(&self) -> &Connection {
        &self.to
    }

    /// The one at the other end has gone.
    pub fn is_closed(&self) -> bool {
        self.to.is_closed()
    }

    pub async fn ask<R>(
        &self,
        place: &Place,
        interface: &str,
        method: &str,
        with: &(impl serde::Serialize + DynamicType),
    ) -> zbus::Result<R>
    where
        R: for<'d> serde::Deserialize<'d> + Type,
    {
        let of = Some(place.of.as_str());
        let answer = self.to.call_method(of, place.path.as_str(), Some(interface), method, with).await?;
        answer.body().deserialize::<R>()
    }

    pub async fn property<R>(&self, place: &Place, interface: &str, name: &str) -> zbus::Result<R>
    where
        R: TryFrom<OwnedVariant>,
    {
        let got: OwnedVariant = self.ask(place, PROPERTIES, "Get", &(interface, name)).await?;
        R::try_from(got).map_err(|_| zbus::Error::Failure(format!("{name} is of another kind")))
    }

    pub async fn set(&self, place: &Place, interface: &str, name: &str, to: Variant<'_>) -> zbus::Result<()> {
        self.ask(place, PROPERTIES, "Set", &(interface, name, to)).await
    }
}

fn open(builder: Builder<'_>, patience: Duration) -> Result<Bus, String> {
    let to = zbus::block_on(builder.method_timeout(patience).build()).map_err(|e| e.to_string())?;
    Ok(Bus { to })
}

/// Wait for an answer on this thread.
pub fn wait<F: Future>(answer: F) -> F::Output {
    zbus::block_on(answer)
}

/// The next one that comes.
pub async fn next<S: Stream + Unpin>(from: &mut S) -> Option<S::Item> {
    std::future::poll_fn(|context| Pin::new(&mut *from).poll_next(context)).await
}

/// All of these at once, in their order.
pub async fn all<T>(questions: impl IntoIterator<Item = impl Future<Output = T>>) -> Vec<T> {
    let mut open: Vec<_> = questions.into_iter().map(|question| (Box::pin(question), None)).collect();
    std::future::poll_fn(|context| {
        let mut done = true;
        for (question, answer) in open.iter_mut().filter(|(_, answer)| answer.is_none()) {
            match Pin::as_mut(question).poll(context) {
                Poll::Ready(got) => *answer = Some(got),
                Poll::Pending => done = false,
            }
        }
        if done { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    open.into_iter().filter_map(|(_, answer)| answer).collect()
}

/// Both of these at once.
pub async fn both<A, B>(a: impl Future<Output = A>, b: impl Future<Output = B>) -> (A, B) {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut got_a, mut got_b) = (None, None);
    std::future::poll_fn(|context| {
        if got_a.is_none()
            && let Poll::Ready(got) = a.as_mut().poll(context)
        {
            got_a = Some(got);
        }
        if got_b.is_none()
            && let Poll::Ready(got) = b.as_mut().poll(context)
        {
            got_b = Some(got);
        }
        match (got_a.take(), got_b.take()) {
            (Some(a), Some(b)) => Poll::Ready((a, b)),
            (a, b) => {
                (got_a, got_b) = (a, b);
                Poll::Pending
            }
        }
    })
    .await
}
