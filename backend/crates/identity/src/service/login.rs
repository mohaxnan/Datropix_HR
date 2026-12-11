//! The authorize round trip: login start and callback (ADR-0017 D2.4–D2.9, D5). A child module of
//! [`super`] so it shares the private parts of [`Identity`].

use super::*;

/// Which attempt of a round trip this is, carried as the first character of the nonce (the
/// nonce comes back inside the signed ID token, so it cannot be changed on the way). Only a
/// [`Attempt::First`] login may be redirected automatically, and only once (D2.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attempt {
    First,
    Restarted,
    StepUp,
    Reauth,
}

impl Attempt {
    fn marker(self) -> char {
        match self {
            Attempt::First => 'n',
            Attempt::Restarted => 'r',
            Attempt::StepUp => 's',
            Attempt::Reauth => 'a',
        }
    }

    fn of_nonce(nonce: &str) -> Option<Self> {
        match nonce.split_once('.')?.0 {
            "n" => Some(Attempt::First),
            "r" => Some(Attempt::Restarted),
            "s" => Some(Attempt::StepUp),
            "a" => Some(Attempt::Reauth),
            _ => None,
        }
    }

    fn flow(self) -> &'static str {
        if self == Attempt::Reauth {
            "reauth"
        } else {
            "login"
        }
    }
}

impl Identity {
    /// Starts an authorize round trip (D2.4). `pre_session_token` = the browser's current
    /// pre-session cookie, reused when well-formed so parallel tabs keep working.
    pub async fn start(
        &self,
        purpose: Purpose,
        pre_session_token: Option<&str>,
        session: Option<&CurrentSession>,
        force_login: bool,
    ) -> Result<LoginStart, AppError> {
        let now = self.clock.now();
        let (attempt, acr, max_age, prompt_login) = match (purpose, session) {
            (Purpose::Login, None) => (Attempt::First, Loa::Password, MAX_ABSOLUTE, force_login),
            (Purpose::Login, Some(session)) => (
                Attempt::First,
                Loa::Password,
                session.expires_at - now,
                force_login,
            ),
            (Purpose::StepUp, Some(session)) => (
                Attempt::StepUp,
                Loa::PasswordAndOtp,
                session.expires_at - now,
                force_login,
            ),
            (Purpose::Reauth, Some(session)) => {
                let acr = if self
                    .mfa_required(session.user_id, session.tenant_id)
                    .await?
                {
                    Loa::PasswordAndOtp
                } else {
                    Loa::Password
                };
                (Attempt::Reauth, acr, TimeDelta::zero(), true)
            }
            (Purpose::StepUp | Purpose::Reauth, None) => {
                return Err(AppError::new(
                    ErrorCode::Unauthenticated,
                    "Authentication is required.",
                ));
            }
        };
        self.begin_round_trip(pre_session_token, attempt, acr, max_age, prompt_login)
            .await
    }

    async fn begin_round_trip(
        &self,
        pre_session_token: Option<&str>,
        attempt: Attempt,
        acr: Loa,
        max_age: TimeDelta,
        prompt_login: bool,
    ) -> Result<LoginStart, AppError> {
        let random = |_| AppError::internal();
        let pre_session_token = match pre_session_token.filter(|t| is_token_shape(t)) {
            Some(existing) => existing.to_owned(),
            None => crypto::random_token().map_err(random)?,
        };
        let state = crypto::random_token().map_err(random)?;
        let nonce = format!(
            "{}.{}",
            attempt.marker(),
            crypto::random_token().map_err(random)?
        );
        let verifier = crypto::random_token().map_err(random)?;
        self.store
            .put_login_state(
                &sha256(state.as_bytes()),
                &sha256(pre_session_token.as_bytes()),
                &nonce,
                &verifier,
                attempt.flow(),
            )
            .await?;
        let authorize_url = self.authorize_url(
            &state,
            &nonce,
            &verifier,
            acr,
            max_age.num_seconds().max(0),
            prompt_login,
        );
        Ok(LoginStart {
            authorize_url,
            csrf_token: csrf_token_for(&pre_session_token),
            pre_session_token,
        })
    }

    fn authorize_url(
        &self,
        state: &str,
        nonce: &str,
        verifier: &str,
        acr: Loa,
        max_age_seconds: i64,
        prompt_login: bool,
    ) -> String {
        let mut url: Url = self.config.oidc_endpoint("auth");
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("response_type", "code")
                .append_pair("client_id", &self.config.login_client.client_id)
                .append_pair("redirect_uri", self.config.redirect_uri.as_str())
                .append_pair("scope", "openid")
                .append_pair("state", state)
                .append_pair("nonce", nonce)
                .append_pair("code_challenge", &crypto::pkce_challenge(verifier))
                .append_pair("code_challenge_method", "S256")
                .append_pair("acr_values", acr.acr_value())
                .append_pair("max_age", &max_age_seconds.to_string());
            if prompt_login {
                query.append_pair("prompt", "login");
            }
        }
        url.into()
    }

    /// The callback POST (D2.5–D2.9). Any refusal is the same generic 401, recorded as a security
    /// event; a CSRF failure is 403.
    pub async fn callback(
        &self,
        input: CallbackInput<'_>,
        session: Option<&CurrentSession>,
        info: RequestInfo,
    ) -> Result<Outcome, AppError> {
        let Some(pre_session_token) = input.pre_session_token.filter(|t| is_token_shape(t)) else {
            return Err(request_refused());
        };
        if !input
            .csrf_token
            .is_some_and(|csrf| csrf_matches(pre_session_token, csrf))
        {
            return Err(request_refused());
        }
        match self
            .complete(&input, pre_session_token, session, info)
            .await
        {
            Ok(outcome) => Ok(outcome),
            Err(Refusal::Refused(Refused { user_id, reauth })) => {
                let kind = if reauth {
                    SecurityEventKind::ReauthRefused
                } else {
                    SecurityEventKind::CallbackRefused
                };
                self.store
                    .security_event(kind, user_id, info.source, info.request_id)
                    .await;
                Err(sign_in_refused())
            }
            Err(Refusal::Error(error)) => Err(error),
        }
    }

    async fn complete(
        &self,
        input: &CallbackInput<'_>,
        pre_session_token: &str,
        session: Option<&CurrentSession>,
        info: RequestInfo,
    ) -> Result<Outcome, Refusal> {
        let refused = Refused {
            user_id: None,
            reauth: false,
        };
        if input.code.is_empty() || input.code.len() > 2048 || !is_token_shape(input.state) {
            return Err(refused.into());
        }
        let state = self
            .store
            .take_login_state(
                &sha256(input.state.as_bytes()),
                &sha256(pre_session_token.as_bytes()),
            )
            .await?
            .ok_or(refused)?;
        let attempt = Attempt::of_nonce(&state.nonce).ok_or(refused)?;
        let reauth = state.flow == "reauth";
        if reauth != (attempt == Attempt::Reauth) {
            return Err(refused.into());
        }
        let refused = Refused {
            user_id: None,
            reauth,
        };

        let id_token = self
            .keycloak
            .exchange_code(input.code, &state.code_verifier)
            .await
            .map_err(|error| match error {
                // Keycloak answered: the code is bad, used, expired or the verifier is wrong.
                KeycloakError::Status(400) => Refusal::from(refused),
                // Our client credentials were refused: a deployment problem, not the user's.
                KeycloakError::Status(401) => {
                    tracing::error!("keycloak refused the login client's credentials");
                    Refusal::from(refused)
                }
                other => Refusal::Error(keycloak_unavailable(other)),
            })?;
        let now = self.clock.now();
        let claims = id_token::validate(
            &self.keycloak,
            &id_token,
            &Expected {
                issuer: self.config.issuer_str(),
                client_id: &self.config.login_client.client_id,
                nonce: &state.nonce,
                now,
            },
        )
        .await
        .map_err(|error| {
            tracing::warn!(error = %error, "id token refused");
            match error {
                id_token::TokenError::Keycloak(other) => {
                    Refusal::Error(keycloak_unavailable(other))
                }
                _ => Refusal::from(refused),
            }
        })?;
        // Brokered logins need the tenant's SSO connection (D4.3); none exists before card part 3
        // and ADR-0016 SSO, so a brokered login opens nothing (fail closed).
        if claims.identity_provider.is_some() {
            return Err(refused.into());
        }
        let user = self
            .store
            .find_user_by_subject(&claims.issuer, &claims.subject)
            .await?
            .filter(|user| user.active)
            .ok_or(refused)?;
        let refused = Refused {
            user_id: Some(user.user_id),
            reauth,
        };
        if let Some(email) = &claims.email
            && email.expose().trim().to_lowercase() != *user.email.expose()
        {
            // D4.2 / KC-13: never copied, only recorded.
            self.store
                .security_event(
                    SecurityEventKind::EmailMismatch,
                    Some(user.user_id),
                    info.source,
                    info.request_id,
                )
                .await;
        }

        let memberships = self.store.list_memberships(user.user_id).await?;
        let target = if reauth {
            let session = session
                .filter(|s| s.user_id == user.user_id)
                .ok_or(refused)?;
            if now - claims.auth_time > REAUTH_MAX_AGE {
                return Err(refused.into());
            }
            memberships
                .iter()
                .find(|m| m.tenant_id == session.tenant_id)
        } else {
            choose_tenant(&memberships, input.tenant_id, claims.acr)
        }
        .ok_or(refused)?
        .clone();

        let tenant = TenantContext {
            tenant_id: target.tenant_id,
        };
        let mut tx = self.store.database().begin_tenant(&tenant).await?;
        let timeouts = Store::timeouts_in(&mut tx).await?;
        let needed = if target.mfa_required {
            Loa::PasswordAndOtp
        } else {
            Loa::Password
        };
        let absolute_end =
            claims.auth_time + TimeDelta::seconds(i64::from(timeouts.absolute_seconds));
        let remaining = absolute_end - now;
        if remaining < MIN_REMAINING {
            // D2.8: no session; one restart with fresh credentials.
            return self
                .redirect(
                    attempt,
                    pre_session_token,
                    needed,
                    TimeDelta::zero(),
                    true,
                    refused,
                )
                .await;
        }
        if claims.acr < needed {
            // D5: the company needs MFA and the login did not reach LoA 2 → step-up round trip.
            return self
                .redirect(
                    attempt,
                    pre_session_token,
                    needed,
                    remaining,
                    false,
                    refused,
                )
                .await;
        }

        let session_token =
            crypto::random_token().map_err(|_| Refusal::Error(AppError::internal()))?;
        let token_hash = sha256(session_token.as_bytes());
        let replace = session
            .filter(|s| s.user_id == user.user_id)
            .map(|s| s.token_hash);
        let created = Store::create_session(
            &mut tx,
            &CreateSession {
                issuer: &claims.issuer,
                subject: &claims.subject,
                tenant_id: target.tenant_id,
                token_hash: &token_hash,
                authenticated_at: claims.auth_time,
                mfa_verified: claims.acr.is_mfa(),
                kc_sid: &claims.sid,
                timeouts,
                replace_token_hash: replace.as_ref(),
            },
        )
        .await?
        .ok_or(refused)?;
        let membership_id = Store::membership_id_in(&mut tx, user.user_id)
            .await?
            .ok_or(refused)?;
        audit::record(
            &mut tx,
            &Actor::User {
                user_id: user.user_id,
                membership_id: Some(membership_id),
            },
            &info.meta(),
            AuditEvent {
                action: SESSION_CREATE,
                entity_type: "session",
                entity_id: Some(created.session_id),
                before: None,
                after: Some(json!({
                    "mfa_verified": claims.acr.is_mfa(),
                    "reauthenticated": reauth,
                })),
            },
        )
        .await?;
        tx.commit().await?;

        // A session of another person in this browser ends here (a new login replaces it).
        if let Some(previous) = session.filter(|s| s.user_id != user.user_id) {
            self.store.revoke_session(&previous.token_hash).await?;
        }
        let kind = if reauth {
            SecurityEventKind::ReauthSucceeded
        } else {
            SecurityEventKind::LoginSucceeded
        };
        self.store
            .security_event(kind, Some(user.user_id), info.source, info.request_id)
            .await;
        Ok(Outcome::SignedIn(SignedIn {
            view: session_view(&created, membership_id, &session_token, memberships),
            session_token,
        }))
    }

    /// One automatic redirect, only from a first attempt (D2.8: "one automatic restart only").
    async fn redirect(
        &self,
        attempt: Attempt,
        pre_session_token: &str,
        acr: Loa,
        max_age: TimeDelta,
        restart: bool,
        refused: Refused,
    ) -> Result<Outcome, Refusal> {
        if attempt != Attempt::First {
            return Err(refused.into());
        }
        let next = if restart {
            Attempt::Restarted
        } else {
            Attempt::StepUp
        };
        let start = self
            .begin_round_trip(Some(pre_session_token), next, acr, max_age, restart)
            .await?;
        Ok(Outcome::Redirect(start))
    }
}

/// The company of a new login: the one the browser asked for (it must be a membership), else the
/// first (by English name) that this login's level satisfies, else the first one (step-up).
fn choose_tenant(
    memberships: &[MembershipRow],
    requested: Option<TenantId>,
    acr: Loa,
) -> Option<&MembershipRow> {
    match requested {
        Some(tenant_id) => memberships.iter().find(|m| m.tenant_id == tenant_id),
        None => memberships
            .iter()
            .find(|m| !m.mfa_required || acr.is_mfa())
            .or_else(|| memberships.first()),
    }
}

/// A callback refusal: the generic 401 answer plus a security event about `user_id` when known.
#[derive(Debug, Clone, Copy)]
struct Refused {
    user_id: Option<UserId>,
    reauth: bool,
}

/// Internal result of a callback: a refusal or a real error (database, Keycloak down).
#[derive(Debug)]
enum Refusal {
    Refused(Refused),
    Error(AppError),
}

impl From<Refused> for Refusal {
    fn from(refused: Refused) -> Self {
        Refusal::Refused(refused)
    }
}

impl From<AppError> for Refusal {
    fn from(error: AppError) -> Self {
        Refusal::Error(error)
    }
}

impl From<db::DbError> for Refusal {
    fn from(error: db::DbError) -> Self {
        Refusal::Error(error.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, mfa_required: bool) -> MembershipRow {
        MembershipRow {
            tenant_id: TenantId::generate(),
            tenant_name_ar: name.into(),
            tenant_name_en: name.into(),
            role_codes: vec![],
            mfa_required,
        }
    }

    #[test]
    fn nonce_markers_round_trip() {
        for attempt in [
            Attempt::First,
            Attempt::Restarted,
            Attempt::StepUp,
            Attempt::Reauth,
        ] {
            let nonce = format!("{}.abc", attempt.marker());
            assert_eq!(Attempt::of_nonce(&nonce), Some(attempt));
        }
        assert_eq!(Attempt::of_nonce("x.abc"), None);
        assert_eq!(Attempt::of_nonce("nabc"), None);
        assert_eq!(Attempt::Reauth.flow(), "reauth");
        assert_eq!(Attempt::StepUp.flow(), "login");
    }

    #[test]
    fn tenant_choice() {
        let mfa = row("A", true);
        let plain = row("B", false);
        let list = vec![mfa.clone(), plain.clone()];
        // LoA 1: the first company it satisfies.
        assert_eq!(
            choose_tenant(&list, None, Loa::Password).unwrap().tenant_id,
            plain.tenant_id
        );
        // LoA 2 satisfies the first one.
        assert_eq!(
            choose_tenant(&list, None, Loa::PasswordAndOtp)
                .unwrap()
                .tenant_id,
            mfa.tenant_id
        );
        // Only MFA companies: the first one (the callback then steps up).
        let only = vec![mfa.clone()];
        assert_eq!(
            choose_tenant(&only, None, Loa::Password).unwrap().tenant_id,
            mfa.tenant_id
        );
        // Requested: exactly that one, or nothing.
        assert_eq!(
            choose_tenant(&list, Some(mfa.tenant_id), Loa::Password)
                .unwrap()
                .tenant_id,
            mfa.tenant_id
        );
        assert!(choose_tenant(&list, Some(TenantId::generate()), Loa::Password).is_none());
        assert!(choose_tenant(&[], None, Loa::PasswordAndOtp).is_none());
    }
}
