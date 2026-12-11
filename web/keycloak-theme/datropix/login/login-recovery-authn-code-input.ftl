<#-- Sign in with one recovery code (when the authenticator app is not at hand). T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign hasError = messagesPerField.existsError('recoveryCodeInput')>
<@layout.registrationLayout displayMessage=!hasError; section>
    <#if section = "header">
        ${msg("auth-recovery-code-header")}
    <#elseif section = "form">
        <p class="dtx-lead"><@dtx.icon name="key"/><span>${msg("dtxRecoveryInputLead")}</span></p>
        <form id="kc-recovery-code-login-form" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
            <div class="dtx-field">
                <label class="dtx-label" for="recoveryCodeInput">${msg("auth-recovery-code-prompt", recoveryAuthnCodesInputBean.codeNumber?c)}</label>
                <input id="recoveryCodeInput" name="recoveryCodeInput" type="text" class="dtx-input dtx-input-code" dir="ltr"
                       autocomplete="one-time-code" autocapitalize="none" spellcheck="false" required autofocus
                       <#if hasError>aria-invalid="true" aria-describedby="input-error"</#if>/>
                <#if hasError>
                    <@dtx.fieldError id="input-error" text=messagesPerField.get('recoveryCodeInput')/>
                </#if>
            </div>
            <@dtx.submit label=msg("doLogIn") name="login" id="kc-login"/>
        </form>
    </#if>
</@layout.registrationLayout>
