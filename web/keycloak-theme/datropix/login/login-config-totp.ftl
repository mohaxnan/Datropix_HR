<#-- OTP set-up: install an app, scan the QR code (or type the key), confirm with a code. T-0095.
     The QR code is a data: PNG rendered by Keycloak (CSP img-src allows data:). The secret is shown only in "manual"
     mode, grouped in fours, in a monospace font. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<#assign totpError = messagesPerField.existsError('totp')>
<#assign labelError = messagesPerField.existsError('userLabel')>
<@layout.registrationLayout displayMessage=!(totpError || labelError); section>
    <#if section = "header">
        ${msg("loginTotpTitle")}
    <#elseif section = "form">
        <p class="dtx-lead">${msg("dtxTotpLead")}</p>
        <ol class="dtx-steps" id="kc-totp-settings">
            <li class="dtx-step">
                <p>${msg("loginTotpStep1")}</p>
                <ul class="dtx-app-list" id="kc-totp-supported-apps">
                    <#list totp.supportedApplications as app>
                        <li>${msg(app)}</li>
                    </#list>
                </ul>
            </li>
            <#if mode?? && mode = "manual">
                <li class="dtx-step">
                    <p>${msg("loginTotpManualStep2")}</p>
                    <p class="dtx-secret" dir="ltr" id="kc-totp-secret-key">${totp.totpSecretEncoded}</p>
                    <p><a class="dtx-link" href="${totp.qrUrl}" id="mode-barcode">${msg("loginTotpScanBarcode")}</a></p>
                </li>
                <li class="dtx-step">
                    <p>${msg("loginTotpManualStep3")}</p>
                    <dl class="dtx-dl">
                        <div><dt>${msg("loginTotpType")}</dt><dd id="kc-totp-type">${msg("loginTotp." + totp.policy.type)}</dd></div>
                        <div><dt>${msg("loginTotpAlgorithm")}</dt><dd id="kc-totp-algorithm" dir="ltr">${totp.policy.getAlgorithmKey()}</dd></div>
                        <div><dt>${msg("loginTotpDigits")}</dt><dd id="kc-totp-digits">${totp.policy.digits}</dd></div>
                        <#if totp.policy.type = "totp">
                            <div><dt>${msg("loginTotpInterval")}</dt><dd id="kc-totp-period">${totp.policy.period}</dd></div>
                        <#elseif totp.policy.type = "hotp">
                            <div><dt>${msg("loginTotpCounter")}</dt><dd id="kc-totp-counter">${totp.policy.initialCounter}</dd></div>
                        </#if>
                    </dl>
                </li>
            <#else>
                <li class="dtx-step">
                    <p>${msg("loginTotpStep2")}</p>
                    <img class="dtx-qr" id="kc-totp-secret-qr-code" src="data:image/png;base64, ${totp.totpSecretQrCode}" alt="${msg('dtxTotpQrAlt')}" width="200" height="200"/>
                    <p><a class="dtx-link" href="${totp.manualUrl}" id="mode-manual">${msg("loginTotpUnableToScan")}</a></p>
                </li>
            </#if>
            <li class="dtx-step">
                <p>${msg("loginTotpStep3")}</p>
            </li>
        </ol>

        <form id="kc-totp-settings-form" class="dtx-form" action="${url.loginAction}" method="post" novalidate>
            <div class="dtx-field">
                <label class="dtx-label" for="totp">${msg("authenticatorCode")} <span class="dtx-required" aria-hidden="true">*</span></label>
                <input id="totp" name="totp" type="text" class="dtx-input dtx-input-code" dir="ltr"
                       autocomplete="one-time-code" inputmode="numeric" maxlength="6" spellcheck="false" required
                       <#if totpError>aria-invalid="true" aria-describedby="input-error-otp-code"</#if>/>
                <#if totpError>
                    <@dtx.fieldError id="input-error-otp-code" text=messagesPerField.get('totp')/>
                </#if>
            </div>
            <input type="hidden" id="totpSecret" name="totpSecret" value="${totp.totpSecret}"/>
            <#if mode??><input type="hidden" id="mode" name="mode" value="${mode}"/></#if>

            <div class="dtx-field">
                <label class="dtx-label" for="userLabel">${msg("loginTotpDeviceName")}<#if totp.otpCredentials?size gte 1> <span class="dtx-required" aria-hidden="true">*</span></#if></label>
                <p class="dtx-help" id="userLabel-help">${msg("loginTotpStep3DeviceName")}</p>
                <input id="userLabel" name="userLabel" type="text" class="dtx-input" autocomplete="off"
                       <#if totp.otpCredentials?size gte 1>required</#if>
                       aria-describedby="userLabel-help<#if labelError> input-error-otp-label</#if>" <#if labelError>aria-invalid="true"</#if>/>
                <#if labelError>
                    <@dtx.fieldError id="input-error-otp-label" text=messagesPerField.get('userLabel')/>
                </#if>
            </div>

            <@dtx.logoutOtherSessions/>

            <div class="dtx-actions">
                <@dtx.submit label=msg("dtxTotpSave") id="saveTOTPBtn"/>
                <#if isAppInitiatedAction??>
                    <button type="submit" class="dtx-button dtx-button-secondary" id="cancelTOTPBtn" name="cancel-aia" value="true" formnovalidate>${msg("doCancel")}</button>
                </#if>
            </div>
        </form>
    </#if>
</@layout.registrationLayout>
