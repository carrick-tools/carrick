import { gqlTotal } from "./bp-gql-total.js";

export const resolvers = {
  Query: {
    order: async (_parent: unknown, args: { id: string }) => {
      const total = gqlTotal(args.id);
      return {
        id: args.id,
        total,
      };
    },
  },
};
