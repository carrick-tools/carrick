// GET /api/v1/tills/:tillId, from the file name and the exported loader.
export type Till = {
  id: string;
  float: number;
};

export async function loader({
  params,
}: {
  params: { tillId: string };
}): Promise<Till> {
  return { id: String(params.tillId), float: 150 };
}
