<#-- Information page: "e-mail sent", "password updated", "link expired / already used", "your account is ready", ...
     T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout displayMessage=false; section>
    <#if section = "header">
        <#if messageHeader??>${kcSanitize(msg("${messageHeader}"))?no_esc}<#else>${message.summary}</#if>
    <#elseif section = "form">
        <div id="kc-info-message">
            <@dtx.alert type=(message.type == 'error')?then('error', (message.type == 'warning')?then('warning', (message.type == 'success')?then('success', 'info'))) role=(message.type == 'error')?then('alert', 'status')>
                <p>${message.summary}<#if requiredActions??><#list requiredActions>: <strong><#items as reqActionItem>${kcSanitize(msg("requiredAction.${reqActionItem}"))?no_esc}<#sep>، </#items></strong></#list></#if></p>
            </@dtx.alert>
            <#if !skipLink??>
                <#if pageRedirectUri?has_content>
                    <a class="dtx-button dtx-button-primary" href="${pageRedirectUri}">${msg("backToApplication")}</a>
                <#elseif actionUri?has_content>
                    <a class="dtx-button dtx-button-primary" href="${actionUri}">${msg("proceedWithAction")}</a>
                <#elseif (client.baseUrl)?has_content>
                    <a class="dtx-button dtx-button-secondary" href="${client.baseUrl}">${msg("backToApplication")}</a>
                </#if>
            </#if>
        </div>
    </#if>
</@layout.registrationLayout>
