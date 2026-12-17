import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { CancelPreview } from './streams';
import styles from './StreamManagement.module.css';

interface CancelStreamModalProps {
  /** Must be referentially stable; a new identity reloads the estimate. */
  loadPreview: () => Promise<CancelPreview>;
  onConfirm: () => void;
  onClose: () => void;
}

export const CancelStreamModal: React.FC<CancelStreamModalProps> = ({
  loadPreview,
  onConfirm,
  onClose,
}) => {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const [preview, setPreview] = useState<CancelPreview | null>(null);
  const [error, setError] = useState<string | null>(null);

  // `showModal` provides the focus trap and inert background natively;
  // closing before removal returns focus to the button that opened it.
  useLayoutEffect(() => {
    const dialog = dialogRef.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  useEffect(() => {
    let active = true;
    loadPreview().then(
      (result) => {
        if (active) setPreview(result);
      },
      (err) => {
        if (active) setError(err instanceof Error ? err.message : 'Unknown error');
      },
    );
    return () => {
      active = false;
    };
  }, [loadPreview]);

  return (
    <dialog
      ref={dialogRef}
      className={styles.dialog}
      aria-labelledby="cancel-stream-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <h3 id="cancel-stream-title">Cancel this stream?</h3>
      <p>Cancellation is irreversible and settles both balances immediately.</p>

      {error && <p role="alert">Could not estimate balances: {error}</p>}
      {!error && !preview && <p>Estimating balances...</p>}
      {preview && (
        <>
          <p>Accrued to recipient: {preview.accrued.toLocaleString()} base units</p>
          <p>Refunded to sender: {preview.refund.toLocaleString()} base units</p>
          <p>Estimated as of now; amounts can change until the transaction confirms.</p>
        </>
      )}

      {/* "Keep stream" comes first so it receives initial focus. */}
      <div className={styles.formGroup}>
        <button type="button" className={styles.secondary} onClick={onClose}>
          Keep stream
        </button>
        <button type="button" className={styles.danger} onClick={onConfirm} disabled={!preview}>
          Confirm cancellation
        </button>
      </div>
    </dialog>
  );
};
