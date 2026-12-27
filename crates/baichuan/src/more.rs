//! Patrols, recording now, the second lens, and who can enter a camera.

use serde::{Deserialize, Serialize};

use crate::xml::{self, Element};
use crate::{Camera, Error, cmd};

/// A round of places that a camera goes through by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patrol {
    /// Its number.
    pub id: u8,
    /// Its name.
    pub name: String,
    /// Whether it is on it now.
    pub going: bool,
}

/// Somebody who can enter a camera.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// The name.
    pub name: String,
    /// Whether it can change the settings, and not only look.
    pub admin: bool,
}

/// A change of who can enter.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserChange {
    /// Somebody new, with a password.
    Add(User, String),
    /// Another password for somebody.
    Password(String, String),
    /// Somebody who cannot enter any more.
    Remove(String),
}

/// Without the passwords.
impl std::fmt::Debug for UserChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Add(user, _) => write!(f, "Add({user:?})"),
            Self::Password(name, _) => write!(f, "Password({name:?})"),
            Self::Remove(name) => write!(f, "Remove({name:?})"),
        }
    }
}

impl Camera {
    /// The rounds that the camera has ready.
    pub async fn patrols(&self, channel: u8) -> Result<Vec<Patrol>, Error> {
        let document = self.ask(cmd::PATROLS, Some(channel), "").await?;
        let patrol = |p: &Element| {
            let id = p.number("patrolId")?;
            let name = p.children.iter().find(|c| c.name == "name").map(|n| n.text.clone());
            let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| (u32::from(id) + 1).to_string());
            (p.number::<u8>("enable") == Some(1)).then(|| Patrol {
                id,
                name,
                going: p.number::<u8>("cruising") == Some(1),
            })
        };
        Ok(document.all("cruise").into_iter().filter_map(patrol).collect())
    }

    /// Starts a round, or stops it.
    pub async fn patrol(&self, channel: u8, id: u8, go: bool) -> Result<(), Error> {
        let word = if go { "startPatrol" } else { "stopPatrol" };
        let inside = format!("<channelId>{channel}</channelId>\n<command>{word}</command>\n<patrolId>{id}</patrolId>");
        self.ask(cmd::PTZ, Some(channel), &xml::body("PtzControl", &inside)).await.map(drop)
    }

    /// Records now for some seconds, in its card or disk, whatever the schedule says. Zero stops it.
    pub async fn record_now(&self, channel: u8, seconds: u32) -> Result<(), Error> {
        let on = u8::from(seconds > 0);
        let inside = format!("<channelId>{channel}</channelId>\n<stat>{on}</stat>\n<duration>{seconds}</duration>");
        self.ask(cmd::RECORD_NOW, Some(channel), &xml::body("manualRec", &inside)).await.map(drop)
    }

    /// Whether a camera has another lens with a video of its own, for [`crate::Quality::Second`]. Those whose
    /// lenses are two channels do not need it.
    pub async fn second_lens(&self, channel: u8) -> Result<bool, Error> {
        let document = self.ask(cmd::ABILITIES, None, "").await?;
        let own = |i: &&Element| i.children.iter().any(|c| c.name == "chnID" && c.text == channel.to_string());
        let items = document.all("item");
        let Some(item) = items.into_iter().find(own) else { return Ok(false) };
        let tracks = item.number::<i64>("supportAutoTrackStream").is_some_and(|n| n > 0);
        Ok(tracks || item.children.iter().any(|c| c.name == "subItem"))
    }

    /// Who can enter.
    pub async fn users(&self) -> Result<Vec<User>, Error> {
        let document = self.ask_as_user(cmd::USERS, "").await?;
        let user = |u: &Element| Some(User { name: u.get("userName")?.into(), admin: u.get("userLevel") == Some("1") });
        Ok(document.all("User").into_iter().filter_map(user).collect())
    }

    /// Changes who can enter. Not whoever is asking: that would leave them out.
    pub async fn change_user(&self, change: &UserChange) -> Result<(), Error> {
        let (name, password, admin, word) = match change {
            UserChange::Add(user, password) => (&user.name, password.as_str(), Some(user.admin), "add"),
            UserChange::Password(name, password) => (name, password.as_str(), None, "modify"),
            UserChange::Remove(name) => (name, "", None, "delete"),
        };
        if name.is_empty() || name == self.user() || (word != "delete" && password.is_empty()) {
            return Err(Error::Unsupported);
        }
        let known = self.users().await?;
        let there = known.iter().find(|u| u.name == *name);
        if there.is_some() == (word == "add") {
            return Err(Error::Refused(400));
        }
        let admin = admin.or(there.map(|u| u.admin)).unwrap_or(false);
        let inside = format!(
            "<User>\n<userName>{}</userName>\n<password>{}</password>\n<userLevel>{}</userLevel>\n\
             <userSetState>{word}</userSetState>\n</User>",
            xml::escape(name),
            xml::escape(password),
            u8::from(admin)
        );
        self.ask_as_user(cmd::SET_USERS, &xml::body("UserList", &inside)).await.map(drop)
    }

    /// Its number, with which it can be reached from anywhere.
    pub async fn number(&self) -> Result<String, Error> {
        let document = self.ask(cmd::UID, None, "").await?;
        document.get("uid").filter(|u| crate::is_uid(u)).map(str::to_owned).ok_or(Error::Unsupported)
    }
}
