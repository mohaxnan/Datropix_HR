<#-- Sign-in (username or e-mail + password). Datropix login theme, T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign hasError = messagesPerField.existsError('username','password')>
<@layout.registrationLayout displayMessage=!hasError displayInfo=false; section>
    <#if section = "header">
        ${msg("loginAccountTitle")}
    <#elseif section = "form">
        <#if realm.password>
            <form id="kc-form-login" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
                <#if hasError>
                    <@dtx.fieldError id="input-error" text=messagesPerField.getFirstError('username','password')/>
                </#if>
                <#if !usernameHidden??>
                    <div class="dtx-field">
                        <label class="dtx-label" for="username"><#if !realm.loginWithEmailAllowed>${msg("username")}<#elseif !realm.registrationEmailAsUsername>${msg("usernameOrEmail")}<#else>${msg("email")}</#if></label>
                        <input id="username" name="username" type="text" class="dtx-input" dir="ltr" value="${(login.username!'')}"
                               autocomplete="username" autocapitalize="none" spellcheck="false" required autofocus
                               <#if hasError>aria-invalid="true" aria-describedby="input-error"</#if>/>
                    </div>
                </#if>

                <div class="dtx-field">
                    <div class="dtx-label-row">
                        <label class="dtx-label" for="password">${msg("password")}</label>
                        <#if realm.resetPasswordAllowed>
                            <a class="dtx-link" href="${url.loginResetCredentialsUrl}">${msg("doForgotPassword")}</a>
                        </#if>
                    </div>
                    <@dtx.passwordInput id="password" name="password" autocomplete="current-password" invalid=hasError describedby=hasError?then("input-error","") autofocus=usernameHidden??/>
                </div>

                <#if realm.rememberMe && !usernameHidden??>
                    <div class="dtx-check">
                        <input id="rememberMe" name="rememberMe" type="checkbox" <#if login.rememberMe??>checked</#if>/>
                        <label for="rememberMe">${msg("rememberMe")}</label>
                    </div>
                </#if>

                <input type="hidden" id="id-hidden-input" name="credentialId" <#if auth?has_content && auth.selectedCredential?has_content>value="${auth.selectedCredential}"</#if>/>
                <@dtx.submit label=msg("doLogIn") name="login" id="kc-login"/>
            </form>
            <p class="dtx-hint"><@dtx.icon name="lock"/><span>${msg("dtxLockoutHint")}</span></p>
        </#if>
    </#if>
</@layout.registrationLayout>
