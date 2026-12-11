<#-- Sign-out confirmation. T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout; section>
    <#if section = "header">
        ${msg("logoutConfirmTitle")}
    <#elseif section = "form">
        <div id="kc-logout-confirm">
            <p class="dtx-lead">${msg("logoutConfirmHeader")}</p>
            <form class="dtx-form" action="${url.logoutConfirmAction}" method="post">
                <input type="hidden" name="session_code" value="${logoutConfirm.code}"/>
                <div class="dtx-actions">
                    <@dtx.submit label=msg("doLogout") name="confirmLogout" id="kc-logout"/>
                    <#if !logoutConfirm.skipLink && (client.baseUrl)?has_content>
                        <a class="dtx-button dtx-button-secondary" href="${client.baseUrl}">${msg("backToApplication")}</a>
                    </#if>
                </div>
            </form>
        </div>
    </#if>
</@layout.registrationLayout>
