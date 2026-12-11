<#-- Datropix login theme: shared macros (T-0095). No inline script, no inline style, no event-handler attributes.
     Icons are inline SVG (no network, no font) drawn with currentColor; every status icon has its own SHAPE
     (WCAG 1.4.1: never color alone). -->

<#macro icon name>
<svg class="dtx-icon" viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
<#switch name>
  <#case "error"><circle cx="12" cy="12" r="10"/><line x1="15" y1="9" x2="9" y2="15"/><line x1="9" y1="9" x2="15" y2="15"/><#break>
  <#case "success"><circle cx="12" cy="12" r="10"/><polyline points="8 12.5 11 15.5 16 9.5"/><#break>
  <#case "warning"><path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/><#break>
  <#case "info"><circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/><#break>
  <#case "eye"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/><#break>
  <#case "eye-off"><path d="M9.9 4.2A10.4 10.4 0 0 1 12 4c6.4 0 10 8 10 8a18 18 0 0 1-2.2 3.2M6.6 6.6A17.6 17.6 0 0 0 2 12s3.6 8 10 8a9.7 9.7 0 0 0 5.4-1.6"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/><line x1="2" y1="2" x2="22" y2="22"/><#break>
  <#case "globe"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/><#break>
  <#case "copy"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/><#break>
  <#case "download"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/><#break>
  <#case "print"><polyline points="6 9 6 2 18 2 18 9"/><path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="8"/><#break>
  <#case "phone"><rect x="5" y="2" width="14" height="20" rx="2"/><line x1="12" y1="18" x2="12.01" y2="18"/><#break>
  <#case "key"><circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6M15.5 7.5l3 3L22 7l-3-3"/><#break>
  <#case "lock"><rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/><#break>
  <#case "mail"><rect x="2" y="4" width="20" height="16" rx="2"/><path d="m22 7-10 6L2 7"/><#break>
  <#case "clock"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/><#break>
  <#case "chevron"><polyline class="dtx-icon-flip" points="9 18 15 12 9 6"/><#break>
  <#case "user"><path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/><#break>
  <#default><circle cx="12" cy="12" r="10"/>
</#switch>
</svg>
</#macro>

<#-- A status box. type: error | warning | success | info. Body is the nested content. -->
<#macro alert type role="status">
<div class="dtx-alert dtx-alert-${type}" role="${role}">
  <@icon name=type/>
  <div class="dtx-alert-body"><#nested></div>
</div>
</#macro>

<#-- Field error text under an input; the input points to it with aria-describedby. -->
<#macro fieldError id text>
<p id="${id}" class="dtx-field-error"><@icon name="error"/><span>${kcSanitize(text)?no_esc}</span></p>
</#macro>

<#-- Password input with a show/hide button. The button is hidden until login.js runs (works without JS). -->
<#macro passwordInput id name autocomplete invalid=false describedby="" autofocus=false>
<div class="dtx-input-group">
  <input id="${id}" name="${name}" type="password" class="dtx-input" dir="ltr" autocomplete="${autocomplete}"
         <#if autofocus>autofocus</#if> <#if invalid>aria-invalid="true"</#if> <#if describedby?has_content>aria-describedby="${describedby}"</#if>/>
  <button type="button" class="dtx-input-addon" data-dtx-password-toggle="${id}" hidden
          aria-label="${msg('showPassword')}" aria-pressed="false"
          data-label-show="${msg('showPassword')}" data-label-hide="${msg('hidePassword')}">
    <span class="dtx-when-hidden"><@icon name="eye"/></span><span class="dtx-when-shown"><@icon name="eye-off"/></span>
  </button>
</div>
</#macro>

<#-- Primary submit button; login.js marks it busy on submit (never `disabled`, so its name/value still post). -->
<#macro submit label name="" id="" variant="primary" value="">
<button type="submit" class="dtx-button dtx-button-${variant}" <#if name?has_content>name="${name}"</#if> <#if id?has_content>id="${id}"</#if> <#if value?has_content>value="${value}"</#if>
        data-dtx-busy-label="${msg('dtxBusy')}"><span class="dtx-button-label">${label}</span></button>
</#macro>

<#-- "Sign out of other devices" checkbox (password, OTP and recovery-code set-up). Checked by default after a
     password change (a reset usually means the old password may be known to someone else). -->
<#macro logoutOtherSessions checked=false>
<div class="dtx-check">
  <input type="checkbox" id="logout-sessions" name="logout-sessions" value="on" <#if checked>checked</#if>/>
  <label for="logout-sessions">${msg("logoutOtherSessions")}</label>
</div>
</#macro>
