<#-- Forgot password: ask for the username or e-mail; Keycloak mails a reset link to the address on record.
     The page never says whether the account exists (Keycloak shows the same "e-mail sent" message either way). T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign hasError = messagesPerField.existsError('username')>
<@layout.registrationLayout displayInfo=true displayMessage=!hasError; section>
    <#if section = "header">
        ${msg("emailForgotTitle")}
    <#elseif section = "form">
        <p class="dtx-lead"><@dtx.icon name="mail"/><span><#if realm.duplicateEmailsAllowed>${msg("emailInstructionUsername")}<#else>${msg("emailInstruction")}</#if></span></p>
        <form id="kc-reset-password-form" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
            <div class="dtx-field">
                <label class="dtx-label" for="username"><#if !realm.loginWithEmailAllowed>${msg("username")}<#elseif !realm.registrationEmailAsUsername>${msg("usernameOrEmail")}<#else>${msg("email")}</#if></label>
                <input id="username" name="username" type="text" class="dtx-input" dir="ltr" value="${(auth.attemptedUsername!'')}"
                       autocomplete="username" autocapitalize="none" spellcheck="false" required autofocus
                       <#if hasError>aria-invalid="true" aria-describedby="input-error-username"</#if>/>
                <#if hasError>
                    <@dtx.fieldError id="input-error-username" text=messagesPerField.get('username')/>
                </#if>
            </div>
            <@dtx.submit label=msg("dtxSendResetLink")/>
        </form>
    <#elseif section = "info">
        <a class="dtx-link dtx-back" href="${url.loginUrl}"><@dtx.icon name="chevron"/><span>${msg("backToLogin")}</span></a>
    </#if>
</@layout.registrationLayout>
