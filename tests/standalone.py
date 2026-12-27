from pathlib import Path
import sys,os,math,json,tempfile,csv

from empty_map import run_tool
def check(cli,plugin,tmp):
 def run(name,**kwargs):
  p=run_tool(cli,plugin,tmp,os.environ,name+'-file',kwargs)
  table=p['tables'][0]
  keys=[f['name'] for f in table['fields']]
  files=[Path(row['attrs'][keys.index('path')]['Text']) for row in table['features']]
  assert all(f.is_file() for f in files)
  return files[0]
 def data(path):return json.loads(path.read_text('utf8'))['features']
 lines=str(run('lineament-demo'))
 assert len(data(Path(lines)))==3
 route=tmp/'route.geojson'
 mask=tmp/'mask.geojson'
 def write(path,kind,coords):
  doc=json.loads(Path(lines).read_text('utf8'))
  doc['features']=[dict(type='Feature',properties={},geometry=dict(type=kind,coordinates=coords))]
  path.write_text(json.dumps(doc),encoding='utf8')
 write(route,'LineString',[[0,0],[4,0],[10,0]])
 write(mask,'Polygon',[[[2,-1],[8,-1],[8,1],[2,1],[2,-1]]])
 merged=data(run('lineament-merge',lines=str(route)))
 assert len(merged)==1 and merged[0]['properties']['length']==10
 clipped=data(run('lineament-density',lines=str(route),mask=str(mask),cell=10))
 assert math.isclose(sum(row['properties']['length'] for row in clipped),4)
 assert len(data(run('lineament-extract',lines=lines,minimum=110)))==1
 assert data(run('lineament-nodes',lines=lines))[0]['properties']['pairs']==3
 assert math.isclose(sum(row['properties']['length'] for row in data(run('lineament-density',lines=lines,cell=30))),200+100*math.sqrt(2))
 assert sum(int(x['count']) for x in csv.DictReader(run('lineament-rose',lines=lines).open()))==3
 assert all(x['properties']['min_angle']==0 for x in data(run('lineament-compare',lines=lines,reference=lines)))
 dem=run('topo-demo-pit')
 assert run('lineament-shade',dem=str(dem)).stat().st_size>100
 points=tmp/'wells.geojson'
 points.write_text(json.dumps(dict(type='FeatureCollection',crs={'type':'name','properties':{'name':'EPSG:32640'}},
   features=[dict(type='Feature',properties={'id':1},geometry=dict(type='Point',coordinates=[500050,6499950]))])),encoding='utf8')
 point=data(run('snap-elevations',points=str(points),dem=str(dem)))[0]
 assert point['geometry']['coordinates'][2]==point['properties']['z']
 print('PASS 8 lineament tools + open pit DEM')
if __name__=='__main__':
 with tempfile.TemporaryDirectory() as t:check(sys.argv[1],sys.argv[2],Path(t))
