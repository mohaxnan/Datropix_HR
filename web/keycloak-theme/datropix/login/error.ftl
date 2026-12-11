<#-- Error page (bad link, unknown client, cookies off, ...). Shows Keycloak's message, the trace id for support and a
     way back. T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout displayMessage=false; section>
    <#if section = "header">
        ${msg("dtxErrorTitle")}
    <#elseif section = "form">
        <div id="kc-error-message">
            <@dtx.alert type="error" role="alert">
                <p>${kcSanitize(message.summary)?no_esc}</p>
            </@dtx.alert>
            <#if traceId??>
                <p class="dtx-muted dtx-trace" id="traceId">${msg("traceIdSupportMessage", traceId)}</p>
            </#if>
            <#if !skipLink??>
                <#if client?? && client.baseUrl?has_content>
                    <a class="dtx-button dtx-button-secondary" id="backToApplication" href="${client.baseUrl}">${msg("backToApplication")}</a>
                </#if>
            </#if>
        </div>
    </#if>
</@layout.registrationLayout>
