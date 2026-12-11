<#-- OTP verify: the 6-digit code from the authenticator app. Datropix login theme, T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign hasError = messagesPerField.existsError('totp')>
<@layout.registrationLayout displayMessage=!hasError; section>
    <#if section = "header">
        ${msg("dtxOtpTitle")}
    <#elseif section = "form">
        <p class="dtx-lead"><@dtx.icon name="phone"/><span>${msg("dtxOtpLead")}</span></p>
        <form id="kc-otp-login-form" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
            <#if otpLogin.userOtpCredentials?size gt 1>
                <fieldset class="dtx-fieldset">
                    <legend class="dtx-label">${msg("dtxOtpChooseDevice")}</legend>
                    <#list otpLogin.userOtpCredentials as otpCredential>
                        <div class="dtx-radio">
                            <input id="kc-otp-credential-${otpCredential?index}" type="radio" name="selectedCredentialId" value="${otpCredential.id}" <#if otpCredential.id == otpLogin.selectedCredentialId>checked</#if>/>
                            <label for="kc-otp-credential-${otpCredential?index}">${otpCredential.userLabel}</label>
                        </div>
                    </#list>
                </fieldset>
            </#if>

            <div class="dtx-field">
                <label class="dtx-label" for="otp">${msg("loginOtpOneTime")}</label>
                <input id="otp" name="otp" type="text" class="dtx-input dtx-input-code" dir="ltr"
                       autocomplete="one-time-code" inputmode="numeric" maxlength="6" spellcheck="false" required autofocus
                       <#if hasError>aria-invalid="true" aria-describedby="input-error-otp-code"</#if>/>
                <#if hasError>
                    <@dtx.fieldError id="input-error-otp-code" text=messagesPerField.get('totp')/>
                </#if>
            </div>
            <@dtx.submit label=msg("dtxVerify") name="login" id="kc-login"/>
        </form>
    </#if>
</@layout.registrationLayout>
