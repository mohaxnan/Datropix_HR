<#-- Front-channel logout: one hidden frame per client, then continue. The base page redirects with an inline
     <script>; here login.js reads data-redirect-uri (the visible "Continue" link works without JS). T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout; section>
    <#if section = "header">
        ${msg("frontchannel-logout.title")}
    <#elseif section = "form">
        <p class="dtx-lead">${msg("frontchannel-logout.message")}</p>
        <ul class="dtx-plain-list">
            <#list logout.clients as client>
                <li>${client.name}<iframe class="dtx-hidden-frame" src="${client.frontChannelLogoutUrl}" title="${client.name}" hidden></iframe></li>
            </#list>
        </ul>
        <#if logout.logoutRedirectUri?has_content>
            <a class="dtx-button dtx-button-primary" id="continue" href="${logout.logoutRedirectUri}" data-dtx-redirect-when-loaded>${msg("doContinue")}</a>
        </#if>
    </#if>
</@layout.registrationLayout>
