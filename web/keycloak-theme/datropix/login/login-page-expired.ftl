<#-- Page expired (back button / old tab): restart or continue the login. T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout; section>
    <#if section = "header">
        ${msg("pageExpiredTitle")}
    <#elseif section = "form">
        <p class="dtx-lead" id="instruction1"><@dtx.icon name="clock"/><span>${msg("dtxPageExpiredLead")}</span></p>
        <div class="dtx-actions">
            <a class="dtx-button dtx-button-primary" id="loginContinueLink" href="${url.loginAction}">${msg("dtxPageExpiredContinue")}</a>
            <a class="dtx-button dtx-button-secondary" id="loginRestartLink" href="${url.loginRestartFlowUrl}">${msg("dtxPageExpiredRestart")}</a>
        </div>
    </#if>
</@layout.registrationLayout>
