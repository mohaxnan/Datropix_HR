<#-- Set a new password (after a reset link, an admin "update password" action, or from the account page). The rules
     shown match the realm policy (ADR-0017 D5: 12–64 characters, not the username / e-mail, not one of the last 3);
     the server still enforces them and returns the exact error. T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign pwError = messagesPerField.existsError('password')>
<#assign confirmError = messagesPerField.existsError('password-confirm')>
<@layout.registrationLayout displayMessage=!(pwError || confirmError); section>
    <#if section = "header">
        ${msg("updatePasswordTitle")}
    <#elseif section = "form">
        <form id="kc-passwd-update-form" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
            <input type="text" name="username" value="${(auth.attemptedUsername)!''}" autocomplete="username" class="dtx-sr-only" tabindex="-1" aria-hidden="true" readonly/>
            <div class="dtx-field">
                <label class="dtx-label" for="password-new">${msg("passwordNew")}</label>
                <p class="dtx-help" id="password-rules">${msg("dtxPasswordRules")}</p>
                <@dtx.passwordInput id="password-new" name="password-new" autocomplete="new-password" invalid=pwError describedby=pwError?then("password-rules input-error-password","password-rules") autofocus=true/>
                <#if pwError>
                    <@dtx.fieldError id="input-error-password" text=messagesPerField.get('password')/>
                </#if>
            </div>
            <div class="dtx-field">
                <label class="dtx-label" for="password-confirm">${msg("passwordConfirm")}</label>
                <@dtx.passwordInput id="password-confirm" name="password-confirm" autocomplete="new-password" invalid=confirmError describedby=confirmError?then("input-error-password-confirm","")/>
                <#if confirmError>
                    <@dtx.fieldError id="input-error-password-confirm" text=messagesPerField.get('password-confirm')/>
                </#if>
            </div>

            <@dtx.logoutOtherSessions checked=true/>

            <div class="dtx-actions">
                <@dtx.submit label=msg("dtxSavePassword") name="login"/>
                <#if isAppInitiatedAction??>
                    <button type="submit" class="dtx-button dtx-button-secondary" name="cancel-aia" value="true" formnovalidate>${msg("doCancel")}</button>
                </#if>
            </div>
        </form>
    </#if>
</@layout.registrationLayout>
