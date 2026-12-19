import React, { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { useHistory, useLocation } from '@docusaurus/router';
import { trackEvent } from '@site/src/analytics';
import { setWebMcpNavigator } from '@site/src/webmcp/register';

// Debounce so search-as-you-type only records the settled query.
const SEARCH_DEBOUNCE_MS = 1000;

export default function Root({ children }: { children: ReactNode }): ReactNode {
  const location = useLocation();
  const history = useHistory();
  const lastTrackedRef = useRef('');

  // Let navigate_page use client-side routing.
  useEffect(() => {
    setWebMcpNavigator((path) => history.push(path));
  }, [history]);

  // Track searches from two places: the ?q= URL param (direct visits and
  // reloads) and the search input itself (the local search plugin updates the
  // URL via history.replaceState, which react-router doesn't see).
  useEffect(() => {
    if (!location.pathname.endsWith('/search')) return;
    const query = new URLSearchParams(location.search).get('q')?.trim();
    if (!query) return;
    const key = `url:${query.toLowerCase()}`;
    if (lastTrackedRef.current === key) return;
    const timer = setTimeout(() => {
      lastTrackedRef.current = key;
      trackEvent('docs-search', { query });
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [location.pathname, location.search]);

  useEffect(() => {
    let searchTimer: ReturnType<typeof setTimeout> | undefined;
    const onInput = (event: Event) => {
      const input = event.target as HTMLInputElement | null;
      if (!input || input.type !== 'search') return;
      if (searchTimer) clearTimeout(searchTimer);
      const query = input.value.trim();
      if (!query) return;
      searchTimer = setTimeout(() => {
        const key = `input:${query.toLowerCase()}`;
        if (lastTrackedRef.current === key) return;
        lastTrackedRef.current = key;
        trackEvent('docs-search', { query });
      }, SEARCH_DEBOUNCE_MS);
    };
    document.addEventListener('input', onInput, true);
    return () => {
      document.removeEventListener('input', onInput, true);
      if (searchTimer) clearTimeout(searchTimer);
    };
  }, []);

  // Track copy-button clicks and outbound links with one delegated listener,
  // so it survives client-side navigation.
  useEffect(() => {
    const onClick = (event: MouseEvent) => {
      const target = event.target as HTMLElement | null;
      if (!target) return;
      if (target.closest('.theme-code-block-copy-button')) {
        trackEvent('code-copy', { page: window.location.pathname });
        return;
      }
      const anchor = target.closest('a[href]');
      const href = anchor?.getAttribute('href');
      if (!href || !/^https?:\/\//i.test(href)) return;
      try {
        const url = new URL(href, window.location.href);
        if (url.origin === window.location.origin) return;
        trackEvent('outbound-link', {
          url: href,
          from: window.location.pathname,
        });
      } catch {
        // Ignore malformed hrefs; don't break navigation.
      }
    };
    document.addEventListener('click', onClick);
    return () => document.removeEventListener('click', onClick);
  }, []);

  return <>{children}</>;
}
