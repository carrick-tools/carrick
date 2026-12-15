import { enqueue } from '@acme/queue';
import { createClient } from '@acme/queue/client';
import { priceOf } from '@acme/conditioned';
import { stockOf } from '@acme/built';
import { missing } from '@acme/nosource';

export async function schedule(orderId: number) {
  const receipt = await enqueue('orders', { orderId });
  const client = createClient();
  const sent = await client.send('orders', { orderId });
  const price = priceOf('sku-1');
  const stock = stockOf('sku-1');
  const gone = missing();
  return { receipt, sent, price, stock, gone };
}
