<#-- Username step of a split username / password flow (not used by the Datropix flows today; kept so the base
     page with its inline onsubmit handler and passkey script is never served). T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign hasError = messagesPerField.existsError('username')>
<@layout.registrationLayout displayMessage=!hasError; section>
    <#if section = "header">
        ${msg("loginAccountTitle")}
    <#elseif section = "form">
        <#if realm.password>
            <form id="kc-form-login" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
                <div class="dtx-field">
                    <label class="dtx-label" for="username"><#if !realm.loginWithEmailAllowed>${msg("username")}<#elseif !realm.registrationEmailAsUsername>${msg("usernameOrEmail")}<#else>${msg("email")}</#if></label>
                    <input id="username" name="username" type="text" class="dtx-input" dir="ltr" value="${(login.username!'')}"
                           autocomplete="username" autocapitalize="none" spellcheck="false" required autofocus
                           <#if hasError>aria-invalid="true" aria-describedby="input-error-username"</#if>/>
                    <#if hasError>
                        <@dtx.fieldError id="input-error-username" text=messagesPerField.get('username')/>
                    </#if>
                </div>
                <@dtx.submit label=msg("doContinue") name="login" id="kc-login"/>
            </form>
        </#if>
    </#if>
</@layout.registrationLayout>
