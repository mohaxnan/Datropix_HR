<#-- Recovery codes: shown ONCE, with copy / download / print and a clear warning (T-0095 AC). Replaces the base page,
     whose copy/download/print logic is an inline <script> and whose checkbox uses an onchange handler.
     Here: the actions live in resources/js/login.js (strings passed as data-* attributes), and "I saved them" is a
     native `required` checkbox inside the form, so the page also works with JavaScript off (codes stay selectable). -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout; section>
    <#if section = "header">
        ${msg("recovery-code-config-header")}
    <#elseif section = "form">
        <@dtx.alert type="warning">
            <p class="dtx-alert-title">${msg("recovery-code-config-warning-title")}</p>
            <p>${msg("recovery-code-config-warning-message")}</p>
        </@dtx.alert>

        <div class="dtx-codes" id="dtx-recovery-codes"
             data-file-name="${msg('dtxRecoveryFileName')}"
             data-file-header="${msg('recovery-codes-download-file-header')}"
             data-file-description="${msg('recovery-codes-download-file-description')}"
             data-file-date="${msg('recovery-codes-download-file-date')}"
             data-copied="${msg('recovery-codes-copied')}"
             data-copy-failed="${msg('dtxRecoveryCopyFailed')}"
             data-downloaded="${msg('dtxRecoveryDownloaded')}">
            <ol class="dtx-codes-list" id="kc-recovery-codes-list" dir="ltr">
                <#list recoveryAuthnCodesConfigBean.generatedRecoveryAuthnCodesList as code>
                    <li><span class="dtx-codes-index">${code?counter}.</span> <span class="dtx-codes-value">${code[0..3]}-${code[4..7]}-${code[8..]}</span></li>
                </#list>
            </ol>
            <div class="dtx-codes-actions" data-dtx-requires-js hidden>
                <button type="button" class="dtx-button dtx-button-secondary" id="copyRecoveryCodes"><@dtx.icon name="copy"/><span>${msg("recovery-codes-copy")}</span></button>
                <button type="button" class="dtx-button dtx-button-secondary" id="downloadRecoveryCodes"><@dtx.icon name="download"/><span>${msg("recovery-codes-download")}</span></button>
                <button type="button" class="dtx-button dtx-button-secondary" id="printRecoveryCodes"><@dtx.icon name="print"/><span>${msg("recovery-codes-print")}</span></button>
            </div>
            <p class="dtx-codes-status" id="dtx-codes-status" role="status" aria-live="polite"></p>
        </div>

        <form id="kc-recovery-codes-settings-form" class="dtx-form" action="${url.loginAction}" method="post">
            <input type="hidden" name="generatedRecoveryAuthnCodes" value="${recoveryAuthnCodesConfigBean.generatedRecoveryAuthnCodesAsString}"/>
            <input type="hidden" name="generatedAt" value="${recoveryAuthnCodesConfigBean.generatedAt?c}"/>
            <input type="hidden" id="userLabel" name="userLabel" value="${msg('recovery-codes-label-default')}"/>

            <div class="dtx-check dtx-check-strong">
                <input type="checkbox" id="kcRecoveryCodesConfirmationCheck" name="kcRecoveryCodesConfirmationCheck" required/>
                <label for="kcRecoveryCodesConfirmationCheck">${msg("recovery-codes-confirmation-message")}</label>
            </div>
            <@dtx.logoutOtherSessions/>

            <div class="dtx-actions">
                <@dtx.submit label=msg("recovery-codes-action-complete") id="saveRecoveryAuthnCodesBtn"/>
                <#if isAppInitiatedAction??>
                    <button type="submit" class="dtx-button dtx-button-secondary" id="cancelRecoveryAuthnCodesBtn" name="cancel-aia" value="true" formnovalidate>${msg("recovery-codes-action-cancel")}</button>
                </#if>
            </div>
        </form>
    </#if>
</@layout.registrationLayout>
