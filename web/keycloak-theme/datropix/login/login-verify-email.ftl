<#-- Verify e-mail: tells the user a link was sent and lets them send it again. T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout displayInfo=true; section>
    <#if section = "header">
        ${msg("emailVerifyTitle")}
    <#elseif section = "form">
        <p class="dtx-lead"><@dtx.icon name="mail"/>
            <span><#if verifyEmail??>${msg("emailVerifyInstruction1", verifyEmail)}<#else>${msg("emailVerifyInstruction4", user.email)}</#if></span>
        </p>
        <#if isAppInitiatedAction??>
            <form id="kc-verify-email-form" class="dtx-form" action="${url.loginAction}" method="post">
                <div class="dtx-actions">
                    <#if verifyEmail??>
                        <@dtx.submit label=msg("emailVerifyResend") variant="secondary"/>
                    <#else>
                        <@dtx.submit label=msg("emailVerifySend")/>
                    </#if>
                    <button type="submit" class="dtx-button dtx-button-secondary" name="cancel-aia" value="true" formnovalidate>${msg("doCancel")}</button>
                </div>
            </form>
        </#if>
    <#elseif section = "info">
        <#if !isAppInitiatedAction??>
            <p class="dtx-muted">${msg("emailVerifyInstruction2")}</p>
            <a class="dtx-button dtx-button-secondary" href="${url.loginAction}">${msg("emailVerifyResend")}</a>
        </#if>
    </#if>
</@layout.registrationLayout>
