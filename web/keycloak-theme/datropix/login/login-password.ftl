<#-- Password step of a split username / password flow (not used by the Datropix flows today; kept so the base
     page with its inline onsubmit handler is never served). T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign hasError = messagesPerField.existsError('password')>
<@layout.registrationLayout displayMessage=!hasError; section>
    <#if section = "header">
        ${msg("doLogIn")}
    <#elseif section = "form">
        <form id="kc-form-login" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
            <div class="dtx-field">
                <div class="dtx-label-row">
                    <label class="dtx-label" for="password">${msg("password")}</label>
                    <#if realm.resetPasswordAllowed>
                        <a class="dtx-link" href="${url.loginResetCredentialsUrl}">${msg("doForgotPassword")}</a>
                    </#if>
                </div>
                <@dtx.passwordInput id="password" name="password" autocomplete="current-password" invalid=hasError describedby=hasError?then("input-error-password","") autofocus=true/>
                <#if hasError>
                    <@dtx.fieldError id="input-error-password" text=messagesPerField.get('password')/>
                </#if>
            </div>
            <@dtx.submit label=msg("doLogIn") name="login" id="kc-login"/>
        </form>
    </#if>
</@layout.registrationLayout>
