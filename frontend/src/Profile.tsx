import React from "react";
import styles from "./Profile.module.css";

interface ProfileData {
  address: string;
  displayName: string;
  joinedDate: string;
  totalStreamsCreated: number;
  totalStreamsReceived: number;
}

interface ProfileProps {
  profile?: ProfileData;
}

export const Profile: React.FC<ProfileProps> = ({ profile: profileProp }) => {
  const [copied, setCopied] = React.useState(false);

  const profile = profileProp ?? {
    address: "",
    displayName: "Anonymous",
    joinedDate: "",
    totalStreamsCreated: 0,
    totalStreamsReceived: 0,
  };

  const handleCopyAddress = async () => {
    if (!profile.address) return;

    try {
      await navigator.clipboard.writeText(profile.address);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch (err) {
      console.error("Failed to copy address:", err);
    }
  };

  return (
    <div className={styles.profile}>
      <h2 className={styles.title}>Profile</h2>
      
      <div className={styles.avatarSection}>
        <div className={styles.avatar}>
          {profile.displayName?.charAt(0)?.toUpperCase() || "A"}
        </div>
        <div className={styles.userInfo}>
          <p className={styles.displayName}>{profile.displayName}</p>
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <p className={styles.address}>{profile.address}</p>
            {profile.address && (
              <button
                type="button"
                onClick={handleCopyAddress}
                title="Copy wallet address to clipboard"
                style={{
                  padding: '4px 8px',
                  minHeight: '24px',
                  minWidth: '24px',
                  border: '1px solid #ccc',
                  borderRadius: '4px',
                  backgroundColor: copied ? '#4CAF50' : '#f5f5f5',
                  color: copied ? '#fff' : '#333',
                  cursor: 'pointer',
                  fontSize: '12px',
                  fontWeight: 'bold',
                  transition: 'all 0.2s ease',
                }}
              >
                {copied ? '✓ Copied' : 'Copy'}
              </button>
            )}
          </div>
        </div>
      </div>

      <div className={styles.stats}>
        <div className={styles.statItem}>
          <span className={styles.statLabel}>Joined</span>
          <span className={styles.statValue}>{profile.joinedDate || "N/A"}</span>
        </div>
        <div className={styles.statItem}>
          <span className={styles.statLabel}>Streams Created</span>
          <span className={styles.statValue}>{profile.totalStreamsCreated}</span>
        </div>
        <div className={styles.statItem}>
          <span className={styles.statLabel}>Streams Received</span>
          <span className={styles.statValue}>{profile.totalStreamsReceived}</span>
        </div>
      </div>
    </div>
  );
};
