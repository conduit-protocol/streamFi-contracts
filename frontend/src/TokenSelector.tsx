import React, {
  useState,
  useEffect,
  useId,
  useImperativeHandle,
  useMemo,
  forwardRef,
} from 'react';
import type { Token } from '../lib/types';
import styles from './TokenSelector.module.css';

const STELLAR_CONTRACT_ID_RE = /^C[A-Z2-7]{55}$/;

// TODO: these placeholder addresses are neither the right length nor a
// verified USDC/XLM Soroban contract ID for any network — shipping a
// financial token selector with an unverified address is unsafe, so the
// preset list is empty until a maintainer supplies real, verified contract
// IDs. Until then, users always go through the validated "custom address"
// path below.
const PRESET_TOKENS: Token[] = [];

const OTHER_OPTION = { address: '__other__', label: 'Other (custom address)...' };

/** Case-insensitive substring match; linear in the length of the searched fields. */
function matchesQuery(token: Token, query: string): boolean {
  return [token.label, token.symbol, token.name, token.address].some((field) =>
    field?.toLowerCase().includes(query),
  );
}

export interface TokenSelectorHandle {
  validate: () => boolean;
}

interface TokenSelectorProps {
  onTokenSelected: (token: string) => void;
  initialToken?: string;
  tokens?: Token[];
}

export const TokenSelector = forwardRef<TokenSelectorHandle, TokenSelectorProps>(
  ({ onTokenSelected, initialToken = '', tokens = PRESET_TOKENS }, ref) => {
    const [mode, setMode] = useState<'preset' | 'custom'>(
      initialToken && !tokens.some((t) => t.address === initialToken)
        ? 'custom'
        : 'preset',
    );
    const [selectedPreset, setSelectedPreset] = useState<string>(
      initialToken && tokens.some((t) => t.address === initialToken)
        ? initialToken
        : '',
    );
    const [customAddress, setCustomAddress] = useState(
      initialToken && !tokens.some((t) => t.address === initialToken)
        ? initialToken
        : '',
    );
    const [validationErrors, setValidationErrors] = useState<string[]>([]);
    const [open, setOpen] = useState(false);
    const [query, setQuery] = useState('');
    const [activeIndex, setActiveIndex] = useState(0);
    const id = useId();
    const listboxId = `${id}-listbox`;
    const optionId = (index: number) => `${id}-option-${index}`;

    // O(n) per query change; "Other" is always last so it stays reachable.
    const options = useMemo(() => {
      const needle = query.trim().toLowerCase();
      const matches = needle ? tokens.filter((t) => matchesQuery(t, needle)) : tokens;
      return [...matches, OTHER_OPTION];
    }, [tokens, query]);

    const selectedLabel = tokens.find((t) => t.address === selectedPreset)?.label ?? '';

    useEffect(() => {
      if (open) {
        document.getElementById(`${id}-option-${activeIndex}`)?.scrollIntoView?.({ block: 'nearest' });
      }
    }, [open, activeIndex, id]);

    const validateToken = (address: string): boolean => {
      const errors: string[] = [];
      if (!address) {
        errors.push('Please select or enter a token address.');
      } else if (!STELLAR_CONTRACT_ID_RE.test(address)) {
        errors.push(
          'Token address must be a valid Soroban contract ID (starts with C, 56 characters).',
        );
      }
      setValidationErrors(errors);
      return errors.length === 0;
    };

    useImperativeHandle(ref, () => ({
      validate: () => {
        const address = mode === 'preset' ? selectedPreset : customAddress;
        return validateToken(address);
      },
    }));

    const openList = (index = 0) => {
      setQuery('');
      setActiveIndex(index);
      setOpen(true);
    };

    const selectOption = (address: string) => {
      setOpen(false);
      if (address === OTHER_OPTION.address) {
        setMode('custom');
        return;
      }
      setSelectedPreset(address);
      if (validateToken(address)) {
        onTokenSelected(address);
      }
    };

    const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
      switch (e.key) {
        case 'ArrowDown':
          e.preventDefault();
          if (!open) openList();
          else setActiveIndex((i) => Math.min(i + 1, options.length - 1));
          break;
        case 'ArrowUp':
          e.preventDefault();
          if (!open) openList(tokens.length);
          else setActiveIndex((i) => Math.max(i - 1, 0));
          break;
        case 'Enter':
          if (!open) return;
          e.preventDefault();
          selectOption(options[activeIndex].address);
          break;
        case 'Escape':
          if (!open) return;
          e.preventDefault();
          setOpen(false);
          break;
      }
    };

    const handleCustomChange = (e: React.ChangeEvent<HTMLInputElement>) => {
      const value = e.target.value;
      setCustomAddress(value);
      validateToken(value);
      if (STELLAR_CONTRACT_ID_RE.test(value)) {
        onTokenSelected(value);
      }
    };

    return (
      <div className="token-selector">
        <label htmlFor={id}>Token</label>

        {mode === 'preset' && (
          <div>
            <input
              id={id}
              role="combobox"
              aria-autocomplete="list"
              aria-expanded={open}
              aria-controls={listboxId}
              aria-activedescendant={open ? optionId(activeIndex) : undefined}
              autoComplete="off"
              placeholder="Search by symbol, name, or contract ID"
              value={open ? query : selectedLabel}
              onClick={() => !open && openList()}
              onChange={(e) => {
                setQuery(e.target.value);
                setActiveIndex(0);
                setOpen(true);
              }}
              onKeyDown={handleKeyDown}
              onBlur={() => setOpen(false)}
            />
            <ul id={listboxId} role="listbox" aria-label="Tokens" className={styles.listbox} hidden={!open}>
              {options.map((option, index) => (
                <li
                  key={option.address}
                  id={optionId(index)}
                  role="option"
                  aria-selected={index === activeIndex}
                  className={styles.option}
                  // Keeps focus in the input so blur doesn't close the list before the click.
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => selectOption(option.address)}
                >
                  {option.label}
                </li>
              ))}
            </ul>
            {open && query.trim() !== '' && options.length === 1 && (
              <p role="status">No matching tokens</p>
            )}
          </div>
        )}

        {mode === 'custom' && (
          <div className="token-selector-custom">
            <input
              value={customAddress}
              onChange={handleCustomChange}
              placeholder="Enter Soroban contract ID (starts with C)"
            />
            <button
              type="button"
              onClick={() => {
                setMode('preset');
                setCustomAddress('');
                setSelectedPreset('');
                setValidationErrors([]);
              }}
            >
              Back to presets
            </button>
          </div>
        )}

        {validationErrors.length > 0 && (
          <ul className="validation-errors">
            {validationErrors.map((err) => (
              <li key={err}>{err}</li>
            ))}
          </ul>
        )}
      </div>
    );
  },
);