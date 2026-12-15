import { enqueue, generatedClient } from '@acme/queue';
import { createClient } from '@acme/queue/client';
import { priceOf } from '@acme/conditioned';
import { stockOf } from '@acme/built';
import { missing } from '@acme/nosource';
import { rateOf } from '@acme/mapped';

export async function schedule(orderId: number) {
  const receipt = await enqueue('orders', { orderId });
  const client = createClient();
  const sent = await client.send('orders', { orderId });
  const price = priceOf('sku-1');
  const stock = stockOf('sku-1');
  const gone = missing();
  const generated = generatedClient();
  const rate = rateOf('eur');
  return { receipt, sent, price, stock, gone, generated, rate };
}
