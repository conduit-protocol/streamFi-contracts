import { 
  TransactionBuilder, 
  Contract, 
  Address, 
  xdr,
  Networks,
  nativeToScVal,
  scValToNative,
} from '@stellar/stellar-sdk';
import { Api, Server as SorobanRpc } from '@stellar/stellar-sdk/rpc';

export interface StreamConfig {
  sender: string;
  recipient: string;
  token: string;
  ratePerSecond: string;
  startTime: string;
  endTime: string;
  clawbackEnabled: boolean;
}

export interface StreamInfo {
  sender: string;
  recipient: string;
  token: string;
  rate_per_second: string;
  start_time: string;
  end_time: string;
  withdrawn: string;
  paused_at: string;
  flags: string;
}

/** Mirrors `FLAG_CANCELLED` in the DripStream contract. */
const FLAG_CANCELLED = 0x04;

/** How `cancel` would split the stream's balance, in token base units. */
export interface CancelPreview {
  accrued: bigint;
  refund: bigint;
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
function extractVal(result: any): any {
  if (!result) return null;
  const val = typeof result.val === 'function' ? result.val() : result.val;
  if (val?.contractData) {
    const cd = typeof val.contractData === 'function' ? val.contractData() : val.contractData;
    return typeof cd.val === 'function' ? cd.val() : cd.val;
  }
  return val;
}

export class StreamSDK {
  private server: SorobanRpc;
  private networkPassphrase: string;

  constructor(rpcUrl: string, networkPassphrase?: string) {
    this.server = new SorobanRpc(rpcUrl);
    this.networkPassphrase = networkPassphrase || 
      (rpcUrl.includes('mainnet') 
        ? Networks.PUBLIC 
        : Networks.TESTNET);
  }

  /**
   * Set an operator for a stream
   * Only the sender can call this
   */
  async setOperator(
    streamId: string,
    caller: string,
    operator: string,
    sourceAccount: string
  ): Promise<string> {
    const account = await this.server.getAccount(sourceAccount);
    
    const transaction = new TransactionBuilder(account, {
      fee: '100',
      networkPassphrase: this.networkPassphrase,
    })
      .addOperation(
        new Contract(streamId).call(
          'set_operator',
          Address.fromString(caller).toScVal(),
          Address.fromString(operator).toScVal(),
        )
      )
      .setTimeout(30)
      .build();

    const prepared = await this.server.prepareTransaction(transaction);
    return prepared.toXDR();
  }

  /**
   * Revoke the operator for a stream
   * Only the sender can call this
   */
  async revokeOperator(
    streamId: string,
    caller: string,
    sourceAccount: string
  ): Promise<string> {
    const account = await this.server.getAccount(sourceAccount);
    
    const transaction = new TransactionBuilder(account, {
      fee: '100',
      networkPassphrase: this.networkPassphrase,
    })
      .addOperation(
        new Contract(streamId).call(
          'revoke_operator',
          Address.fromString(caller).toScVal(),
        )
      )
      .setTimeout(30)
      .build();

    const prepared = await this.server.prepareTransaction(transaction);
    return prepared.toXDR();
  }

  /**
   * Extend the duration of a stream
   * Only sender or operator can call this
   */
  async extendDuration(
    streamId: string,
    caller: string,
    extraTimeSeconds: string,
    sourceAccount: string
  ): Promise<string> {
    const account = await this.server.getAccount(sourceAccount);
    
    const transaction = new TransactionBuilder(account, {
      fee: '100',
      networkPassphrase: this.networkPassphrase,
    })
      .addOperation(
        new Contract(streamId).call(
          'extend_duration',
          Address.fromString(caller).toScVal(),
          nativeToScVal(BigInt(extraTimeSeconds), { type: 'u64' }),
        )
      )
      .setTimeout(30)
      .build();

    const prepared = await this.server.prepareTransaction(transaction);
    return prepared.toXDR();
  }

  /**
   * Top up and extend duration in a single operation
   * Only sender or operator can call this
   */
  async topUpAndExtend(
    streamId: string,
    caller: string,
    amount: string,
    extraTimeSeconds: string,
    sourceAccount: string
  ): Promise<string> {
    const account = await this.server.getAccount(sourceAccount);
    
    const transaction = new TransactionBuilder(account, {
      fee: '100',
      networkPassphrase: this.networkPassphrase,
    })
      .addOperation(
        new Contract(streamId).call(
          'top_up_and_extend',
          Address.fromString(caller).toScVal(),
          nativeToScVal(BigInt(amount), { type: 'i128' }),
          nativeToScVal(BigInt(extraTimeSeconds), { type: 'u64' }),
        )
      )
      .setTimeout(30)
      .build();

    const prepared = await this.server.prepareTransaction(transaction);
    return prepared.toXDR();
  }

  /**
   * Cancel a stream, settling accrued and unstreamed balances
   */
  async cancel(
    streamId: string,
    caller: string,
    sourceAccount: string
  ): Promise<string> {
    const account = await this.server.getAccount(sourceAccount);

    const transaction = new TransactionBuilder(account, {
      fee: '100',
      networkPassphrase: this.networkPassphrase,
    })
      .addOperation(
        new Contract(streamId).call('cancel', Address.fromString(caller).toScVal())
      )
      .setTimeout(30)
      .build();

    const prepared = await this.server.prepareTransaction(transaction);
    return prepared.toXDR();
  }

  /**
   * Estimate the settlement `cancel` would perform now, using the same
   * arithmetic as the contract: the recipient gets `min(withdrawable, balance)`
   * and the sender gets the remainder.
   */
  async getCancelPreview(streamId: string, sourceAccount: string): Promise<CancelPreview> {
    const account = await this.server.getAccount(sourceAccount);

    // Simulation runs a view function without submitting a transaction.
    const read = async <T>(contractId: string, method: string, ...args: xdr.ScVal[]): Promise<T> => {
      const transaction = new TransactionBuilder(account, {
        fee: '100',
        networkPassphrase: this.networkPassphrase,
      })
        .addOperation(new Contract(contractId).call(method, ...args))
        .setTimeout(30)
        .build();

      const simulation = await this.server.simulateTransaction(transaction);
      if (Api.isSimulationError(simulation)) {
        throw new Error(simulation.error);
      }
      if (!simulation.result) {
        throw new Error(`No result returned by ${method}`);
      }
      return scValToNative(simulation.result.retval) as T;
    };

    const info = await read<{ token: string; flags: number }>(streamId, 'info');
    if (info.flags & FLAG_CANCELLED) {
      throw new Error('This stream is already cancelled.');
    }

    const [withdrawable, balance] = await Promise.all([
      read<bigint>(streamId, 'withdrawable'),
      read<bigint>(info.token, 'balance', Address.fromString(streamId).toScVal()),
    ]);

    const accrued = withdrawable < balance ? withdrawable : balance;
    return { accrued, refund: balance - accrued };
  }

  /**
   * Get the current operator for a stream
   */
  async getOperator(streamId: string): Promise<string | null> {
    const result = await this.server.getContractData(
      streamId,
      xdr.ScVal.scvSymbol('operator')
    );
    const val = extractVal(result);
    if (val && val.address) {
      return (typeof val.address === 'function' ? val.address() : val.address).toString();
    }
    return null;
  }

  /**
   * Get stream information
   */
  async getStreamInfo(streamId: string): Promise<StreamInfo> {
    const result = await this.server.getContractData(
      streamId,
      xdr.ScVal.scvSymbol('info')
    );
    const val = extractVal(result);
    if (!val) {
      throw new Error('Stream info not found');
    }

    const vec = typeof val.vec === 'function' ? val.vec() : val.vec;
    const getItem = (idx: number) => vec?.[idx];
    return {
      sender: getItem(0)?.address?.()?.toString() || '',
      recipient: getItem(1)?.address?.()?.toString() || '',
      token: getItem(2)?.address?.()?.toString() || '',
      rate_per_second: getItem(3)?.i128?.()?.toString() || '0',
      start_time: getItem(4)?.u64?.()?.toString() || '0',
      end_time: getItem(5)?.u64?.()?.toString() || '0',
      withdrawn: getItem(6)?.i128?.()?.toString() || '0',
      paused_at: getItem(7)?.u64?.()?.toString() || '0',
      flags: getItem(8)?.u32?.()?.toString() || '0',
    };
  }

  /**
   * Get withdrawable balance for a stream
   */
  async getWithdrawable(streamId: string): Promise<string> {
    const result = await this.server.getContractData(
      streamId,
      xdr.ScVal.scvSymbol('withdrawable')
    );
    const val = extractVal(result);
    if (val && val.i128) {
      return (typeof val.i128 === 'function' ? val.i128() : val.i128).toString();
    }
    return '0';
  }

  /**
   * Check if clawback is enabled for a stream
   */
  async isClawbackEnabled(streamId: string): Promise<boolean> {
    const result = await this.server.getContractData(
      streamId,
      xdr.ScVal.scvSymbol('clawback_enabled')
    );
    const val = extractVal(result);
    if (val && val.bool !== undefined) {
      return typeof val.bool === 'function' ? val.bool() : val.bool;
    }
    return false;
  }

  /**
   * Get total streamed amount
   */
  async getStreamedTotal(streamId: string): Promise<string> {
    const result = await this.server.getContractData(
      streamId,
      xdr.ScVal.scvSymbol('total_streamed')
    );
    const val = extractVal(result);
    if (val && val.i128) {
      return (typeof val.i128 === 'function' ? val.i128() : val.i128).toString();
    }
    return '0';
  }

  /** Alias matching the on-chain `total_streamed()` view method. */
  async getTotalStreamed(streamId: string): Promise<string> {
    return this.getStreamedTotal(streamId);
  }
}