<#-- Datropix login theme layout (T-0095, ADR-0017 R8). Replaces base/template.ftl for EVERY login page, including
     pages this theme does not override, so no page gets Keycloak's inline <script> blocks or onclick handlers.
     Rules (checked by web/keycloak-theme/theme.test.ts):
       - no inline <script>, no on*= attributes, no style= attributes, no javascript: URLs
       - the only ?no_esc is on kcSanitize(...) output
       - the realm's displayNameHtml is never rendered (it is HTML from config); the plain displayName is, escaped
     A strict CSP <meta> backs this up in the browser; the realm's CSP header still applies on top of it. -->
<#import "dtx.ftl" as dtx>
<#macro registrationLayout bodyClass="" displayInfo=false displayMessage=true displayRequiredFields=false>
<!DOCTYPE html>
<html lang="${lang}" dir="<#if realm.internationalizationEnabled && (locale.rtl)!false>rtl<#else>ltr</#if>">
<head>
    <meta charset="utf-8">
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; object-src 'none'">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="robots" content="noindex, nofollow">
    <meta name="referrer" content="no-referrer">
    <meta name="color-scheme" content="light">
    <title>${msg("loginTitle", (realm.displayName!realm.name))}</title>
    <link rel="icon" href="${url.resourcesPath}/img/favicon.svg" type="image/svg+xml">
    <link rel="stylesheet" href="${url.resourcesPath}/css/tokens.css">
    <link rel="stylesheet" href="${url.resourcesPath}/css/fonts.css">
    <link rel="stylesheet" href="${url.resourcesPath}/css/login.css">
    <script type="module" src="${url.resourcesPath}/js/login.js"></script>
</head>
<body class="dtx-body ${bodyClass}" data-page-id="login-${pageId!''}"
      data-sso-url="${url.ssoLoginInOtherTabsUrl}"<#if authenticationSession??> data-auth-session-hash="${authenticationSession.authSessionIdHash}"</#if>>
<a class="dtx-skip-link" href="#dtx-main">${msg("dtxSkipToContent")}</a>
<div class="dtx-page">
    <header class="dtx-topbar">
        <div class="dtx-brand">
            <span class="dtx-brand-mark" aria-hidden="true"></span>
            <span class="dtx-brand-name">${msg("dtxProductName")}</span>
        </div>
        <#if realm.internationalizationEnabled && locale.supported?size gt 1>
            <details class="dtx-lang" id="dtx-lang">
                <summary class="dtx-lang-trigger">
                    <@dtx.icon name="globe"/>
                    <span class="dtx-sr-only">${msg("dtxLanguage")}: </span><span>${locale.current}</span>
                </summary>
                <ul class="dtx-lang-menu">
                    <#list locale.supported as l>
                        <li><a class="dtx-lang-item" href="${l.url}"<#if (l.languageTag)??> lang="${l.languageTag}" hreflang="${l.languageTag}"<#if l.languageTag == lang> aria-current="true"</#if></#if>>${l.label}</a></li>
                    </#list>
                </ul>
            </details>
        </#if>
    </header>

    <main id="dtx-main" class="dtx-main">
        <div class="dtx-card">
            <p class="dtx-tenant">${realm.displayName!realm.name}</p>
            <h1 class="dtx-title" id="kc-page-title"><#nested "header"></h1>

            <#if auth?has_content && auth.showUsername() && !auth.showResetCredentials()>
                <#nested "show-username">
                <div class="dtx-user" id="kc-username">
                    <@dtx.icon name="user"/>
                    <span class="dtx-user-name" dir="ltr" id="kc-attempted-username">${auth.attemptedUsername}</span>
                    <a class="dtx-link dtx-user-restart" id="reset-login" href="${url.loginRestartFlowUrl}">${msg("dtxNotYou")}</a>
                </div>
            </#if>

            <#-- App-initiated actions should not see warning messages about the need to complete the action during login. -->
            <#if displayMessage && message?has_content && (message.type != 'warning' || !isAppInitiatedAction??)>
                <#assign dtxAlertType = (message.type == 'error')?then('error', (message.type == 'success')?then('success', (message.type == 'warning')?then('warning', 'info')))>
                <@dtx.alert type=dtxAlertType role=(message.type == 'error')?then('alert', 'status')>
                    <p>${kcSanitize(message.summary)?no_esc}</p>
                </@dtx.alert>
            </#if>

            <#nested "form">

            <#if auth?has_content && auth.showTryAnotherWayLink()>
                <form id="kc-select-try-another-way-form" class="dtx-secondary-action" action="${url.loginAction}" method="post">
                    <input type="hidden" name="tryAnotherWay" value="on"/>
                    <button type="submit" class="dtx-link-button" id="try-another-way">${msg("doTryAnotherWay")}</button>
                </form>
            </#if>

            <#if switchOrganizationEnabled?? && switchOrganizationEnabled>
                <form id="kc-switch-organization-form" class="dtx-secondary-action" action="${url.loginAction}" method="post">
                    <input type="hidden" name="switchOrganization" value="true"/>
                    <button type="submit" class="dtx-link-button" id="switch-organization">${msg("doSwitchOrganization")}</button>
                </form>
            </#if>

            <#nested "socialProviders">

            <#if displayInfo>
                <div class="dtx-info" id="kc-info">
                    <#nested "info">
                </div>
            </#if>
        </div>
    </main>

    <footer class="dtx-footer">
        <p>${msg("dtxFooterSecure")}</p>
    </footer>
</div>
</body>
</html>
</#macro>
