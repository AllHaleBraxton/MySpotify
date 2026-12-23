//! All accounts, and the preferences of the whole instance. Only admins can
//! change them.

use leptos::prelude::*;
use shared::user::GlobalPreferencesUpdate;
use uuid::Uuid;

use super::State;
use crate::api::admin;

impl State {
    pub fn set_admin(self, user_id: Uuid, admin: bool) {
        self.change(
            admin::set_admin(user_id, admin),
            "Could not set this user admin status",
            move |()| {
                self.accounts.update(|accounts| {
                    for account in accounts {
                        if account.id == user_id {
                            account.admin = admin;
                        }
                    }
                });
            },
        );
    }

    pub fn delete_account(self, user_id: Uuid) {
        self.change(
            admin::delete_account(user_id),
            "Could not delete this user",
            move |()| {
                self.accounts
                    .update(|accounts| accounts.retain(|account| account.id != user_id));
            },
        );
    }

    pub fn merge_accounts(self, from: Uuid, into: Uuid) {
        self.change(
            admin::merge_accounts(from, into),
            "Could not merge these accounts. If an import is running, wait until it ends.",
            move |()| {
                self.accounts
                    .update(|accounts| accounts.retain(|account| account.id != from));
                self.success("Successfully merged the accounts");
            },
        );
    }

    pub fn allow_registrations(self, allowed: bool) {
        let update = GlobalPreferencesUpdate {
            allow_registrations: Some(allowed),
            ..Default::default()
        };
        self.change(
            admin::update_preferences(update),
            format!("Could not update registration status to {allowed}"),
            move |preferences| {
                self.preferences.set(preferences);
                self.success(format!("Updated registration status to {allowed}"));
            },
        );
    }

    pub fn allow_affinity(self, allowed: bool) {
        let update = GlobalPreferencesUpdate {
            allow_affinity: Some(allowed),
            ..Default::default()
        };
        let (done, verb) = if allowed {
            ("Enabled", "enable")
        } else {
            ("Disabled", "disable")
        };
        self.change(
            admin::update_preferences(update),
            format!("Could not {verb} affinity"),
            move |preferences| {
                self.preferences.set(preferences);
                self.success(format!("{done} affinity feature"));
            },
        );
    }
}
