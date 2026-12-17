import React, { useState, useEffect } from "react";
import { gql } from "@apollo/client";
import { useQuery } from "@apollo/client/react";
import styles from "./Dashboard.module.css";
import { StreamCreation } from "./StreamCreation";

export const GET_DASHBOARD_SUMMARY = gql`
  query GetDashboardSummary {
    dashboardSummary {
      activeStreams
      totalStreamed
      totalWithdrawn
    }
  }
`;

type MetricKey = "activeStreams" | "totalStreamed" | "totalWithdrawn";

const DASHBOARD_TIMEOUT_MS = 10_000;

export interface DashboardSummaryData {
  dashboardSummary: {
    activeStreams: number;
    totalStreamed: number;
    totalWithdrawn: number;
  };
}

export const Dashboard: React.FC = () => {
  const { data, loading, error } = useQuery<DashboardSummaryData>(GET_DASHBOARD_SUMMARY);
  const [timedOut, setTimedOut] = useState(false);

  useEffect(() => {
    if (!loading) {
      setTimedOut(false);
      return;
    }
    const timer = setTimeout(() => setTimedOut(true), DASHBOARD_TIMEOUT_MS);
    return () => clearTimeout(timer);
  }, [loading]);

  // FIX for Bug #151: the previous version read
  // `data.dashboardSummary.activeStreams` directly inside useState's
  // initializer to seed the selected metric. That initializer runs on the
  // very first render, before the query has resolved, so `data` was still
  // `undefined` and the component crashed immediately on mount. Seeding
  // with `null` here defers touching the query result until it has
  // actually loaded (see `summary` below), so the initial render can never
  // dereference an undefined value.
  const [selectedMetric, setSelectedMetric] = useState<MetricKey | null>(null);

  const [showCreate, setShowCreate] = useState(false);

  if (timedOut) return <p>Error loading dashboard: Request timed out.</p>;
  if (loading) return <p>Loading dashboard...</p>;
  if (error) return <p>Error loading dashboard: {error.message}</p>;

  const summary = data?.dashboardSummary ?? {
    activeStreams: 0,
    totalStreamed: 0,
    totalWithdrawn: 0,
  };

  // `totalStreamed` distinguishes a first-time user from one whose streams have ended.
  if (summary.activeStreams === 0 && summary.totalStreamed === 0) {
    return (
      <div className={styles.dashboard}>
        <h2 className={styles.title}>Dashboard</h2>
        {showCreate ? (
          <StreamCreation />
        ) : (
          <div className={styles.emptyState}>
            <h3>No streams yet</h3>
            <p>
              A stream pays a recipient continuously, second by second. You need
              their Stellar address, a deposit amount and a rate per second.
            </p>
            <button
              type="button"
              className={styles.ctaButton}
              onClick={() => setShowCreate(true)}
            >
              Create your first stream
            </button>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className={styles.dashboard}>
      <h2 className={styles.title}>Dashboard</h2>
      <ul className={styles.metricList}>
        <li className={styles.metricItem}>
          <button
            className={styles.metricButton}
            onClick={() => setSelectedMetric("activeStreams")}
          >
            Active streams: {summary.activeStreams}
          </button>
        </li>
        <li className={styles.metricItem}>
          <button
            className={styles.metricButton}
            onClick={() => setSelectedMetric("totalStreamed")}
          >
            Total streamed: {summary.totalStreamed}
          </button>
        </li>
        <li className={styles.metricItem}>
          <button
            className={styles.metricButton}
            onClick={() => setSelectedMetric("totalWithdrawn")}
          >
            Total withdrawn: {summary.totalWithdrawn}
          </button>
        </li>
      </ul>
      {selectedMetric && (
        <p className={styles.selectedLabel}>
          Selected metric: {selectedMetric}
        </p>
      )}
    </div>
  );
};
