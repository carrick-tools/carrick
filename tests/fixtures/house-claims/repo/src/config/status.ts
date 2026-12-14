import { readFileSync } from "fs";
import { StatusProbe } from "../health/ping";

const settings = JSON.parse(readFileSync("status.json", "utf8"));

export const probe = new StatusProbe(settings.url);
