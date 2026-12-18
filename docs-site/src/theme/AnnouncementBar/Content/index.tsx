import React from 'react';
import clsx from 'clsx';
import { useLocation } from '@docusaurus/router';
import useDocusaurusContext from '@docusaurus/useDocusaurusContext';
import styles from './styles.module.css';

type AnnouncementCustomFields = {
  announcementBetaContent?: string;
  announcementVersionContent?: string;
  olderDocVersions?: string[];
};

// The latest docs are served at <baseUrl>docs/...; older versions live under
// <baseUrl>docs/<version>/... . Returns true only for older versioned docs,
// so the upgrade notice is hidden on the latest docs and on non-docs pages
// (e.g. the homepage); those pages show only the beta notice.
function isOlderDocsPath(
  pathname: string,
  baseUrl: string,
  olderVersions: string[],
): boolean {
  const docsRoot = `${baseUrl.replace(/\/$/, '')}/docs/`;
  if (!pathname.startsWith(docsRoot)) {
    return false;
  }
  const rest = pathname.slice(docsRoot.length);
  return olderVersions.some(
    (version) => rest === version || rest.startsWith(`${version}/`),
  );
}

export default function AnnouncementBarContent({
  className,
  ...props
}: React.HTMLAttributes<HTMLDivElement>): React.ReactNode {
  const { siteConfig } = useDocusaurusContext();
  const { pathname } = useLocation();
  const {
    announcementBetaContent = '',
    announcementVersionContent = '',
    olderDocVersions = [],
  } = (siteConfig.customFields ?? {}) as AnnouncementCustomFields;
  const showUpgradeNotice =
    Boolean(announcementVersionContent) &&
    isOlderDocsPath(pathname, siteConfig.baseUrl, olderDocVersions);
  const upgradeNotice = showUpgradeNotice
    ? `${announcementVersionContent} &nbsp;·&nbsp; `
    : '';
  const html = `${upgradeNotice}${announcementBetaContent}`;

  return (
    <div
      {...props}
      className={clsx(styles.content, className)}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}
