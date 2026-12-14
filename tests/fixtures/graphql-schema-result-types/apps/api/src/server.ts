import { Hono } from 'hono';
import { createYoga, createSchema } from 'graphql-yoga';
import { readFileSync } from 'node:fs';

interface DepotRow {
  code: string;
  city: string | null;
  openedAt: string | null;
}

interface ParcelRow {
  id: string;
  weightGrams: number | null;
  ratio: number;
  fragile: boolean | null;
  state: 'WAITING' | 'IN_TRANSIT' | 'DELIVERED';
  lastState: 'WAITING' | 'IN_TRANSIT' | 'DELIVERED' | null;
  city: string | null;
  depot: DepotRow | null;
  tags: (string | null)[] | null;
  labels: string[];
  history: DepotRow[] | null;
  sentAt: string;
}

const parcels = new Map<string, ParcelRow>();
const depots = new Map<string, DepotRow>();

const resolvers = {
  Query: {
    parcel: (_parent: unknown, args: { id: string }): ParcelRow | null => parcels.get(args.id) ?? null,
    parcels: (): ParcelRow[] => [...parcels.values()],
    count: (): number => parcels.size,
    serverTime: (): string => new Date().toISOString(),
    depot: (_parent: unknown, args: { code: string }): DepotRow | null => depots.get(args.code) ?? null,
  },
  Mutation: {
    markDelivered: (_parent: unknown, args: { id: string }): ParcelRow => ({ ...parcels.get(args.id)!, state: 'DELIVERED' }),
  },
};

const yoga = createYoga({
  schema: createSchema({
    typeDefs: readFileSync(new URL('./schema.graphql', import.meta.url), 'utf8'),
    resolvers,
  }),
});

const app = new Hono();

app.get('/health', (c) => c.json({ ok: true }));

app.all('/graphql', (c) => yoga.fetch(c.req.raw));

export default app;
