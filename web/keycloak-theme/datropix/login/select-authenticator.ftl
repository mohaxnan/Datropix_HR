<#-- "Try another way": choose authenticator app or recovery code. T-0095. -->
<#import "template.ftl" as layout>
<#import "dtx.ftl" as dtx>
<@layout.registrationLayout displayInfo=false; section>
    <#if section = "header">
        ${msg("loginChooseAuthenticator")}
    <#elseif section = "form">
        <form id="kc-select-credential-form" class="dtx-form" action="${url.loginAction}" method="post">
            <ul class="dtx-choice-list">
                <#list auth.authenticationSelections as authenticationSelection>
                    <li>
                        <button type="submit" class="dtx-choice" name="authenticationExecution" value="${authenticationSelection.authExecId}">
                            <span class="dtx-choice-icon"><#if authenticationSelection.displayName?contains("recovery")><@dtx.icon name="key"/><#elseif authenticationSelection.displayName?contains("otp")><@dtx.icon name="phone"/><#else><@dtx.icon name="lock"/></#if></span>
                            <span class="dtx-choice-body">
                                <span class="dtx-choice-title">${msg('${authenticationSelection.displayName}')}</span>
                                <span class="dtx-choice-help">${msg('${authenticationSelection.helpText}')}</span>
                            </span>
                            <@dtx.icon name="chevron"/>
                        </button>
                    </li>
                </#list>
            </ul>
        </form>
    </#if>
</@layout.registrationLayout>
